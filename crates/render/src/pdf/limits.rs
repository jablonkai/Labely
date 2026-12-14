//! How much a PDF decodes to, checked before hayro decodes it (ADR-0053).
//!
//! A 32 MiB file can hold a Flate stream that inflates to 32 GB, and hayro decodes every
//! stream it needs into memory without a limit. So the streams of the file are measured
//! first, with fixed-size buffers: the compressed ones are inflated and only counted, and
//! image streams are checked by their declared size. Two passes: a scan of the raw bytes
//! runs before hayro parses anything (the cross-reference and object streams it reads while
//! loading), and a pass over hayro's objects sees what the scan cannot (encrypted streams,
//! filters given by reference).

use hayro::hayro_syntax::object::dict::keys::{HEIGHT, IMAGE, SUBTYPE, WIDTH};
use hayro::hayro_syntax::object::{Name, Object};
use hayro::hayro_syntax::{Filter, Pdf};
use labely_core::services::PdfError;
use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};

/// Most bytes one stream may decode to (an A4 page at 600 dpi in RGB is 105 MB).
pub const MAX_STREAM_DECODED: u64 = 128 * 1024 * 1024;
/// Most bytes all the compressed streams of a file may decode to.
pub const MAX_FILE_DECODED: u64 = 512 * 1024 * 1024;
/// Most pixels one image may declare (A4 at 600 dpi is 35 million).
pub const MAX_IMAGE_PIXELS: u64 = 50_000_000;

/// One decoding step of a stream.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Hex,
    A85,
    Flate,
    Lzw,
    RunLength,
    /// An image codec, encryption or an unknown filter: measuring ends here.
    Other,
}

impl Stage {
    fn compresses(self) -> bool {
        matches!(self, Self::Flate | Self::Lzw | Self::RunLength)
    }

    fn from_name(name: &[u8]) -> Self {
        match name {
            b"ASCIIHexDecode" | b"AHx" => Self::Hex,
            b"ASCII85Decode" | b"A85" => Self::A85,
            b"FlateDecode" | b"Fl" => Self::Flate,
            b"LZWDecode" | b"LZW" => Self::Lzw,
            b"RunLengthDecode" | b"RL" => Self::RunLength,
            _ => Self::Other,
        }
    }

    fn from_filter(f: Filter) -> Self {
        match f {
            Filter::AsciiHexDecode => Self::Hex,
            Filter::Ascii85Decode => Self::A85,
            Filter::FlateDecode => Self::Flate,
            Filter::LzwDecode => Self::Lzw,
            Filter::RunLengthDecode => Self::RunLength,
            _ => Self::Other,
        }
    }
}

/// The running total of one file.
#[derive(Debug, Default)]
struct Budget {
    total: u64,
}

impl Budget {
    /// Count one stream: its filters in order and its (decrypted) data.
    fn stream(&mut self, stages: &[Stage], data: &[u8]) -> Result<(), PdfError> {
        let size = decoded_size(stages, data)?;
        if size > MAX_STREAM_DECODED {
            return Err(too_large(format!(
                "a stream in it decodes to more than {MAX_STREAM_DECODED} bytes"
            )));
        }
        self.total += size;
        if self.total > MAX_FILE_DECODED {
            return Err(too_large(format!(
                "its streams decode to more than {MAX_FILE_DECODED} bytes"
            )));
        }
        Ok(())
    }
}

fn too_large(what: String) -> PdfError {
    PdfError::TooLarge(format!("the PDF is too large to draw: {what}"))
}

fn check_image(width: Option<u64>, height: Option<u64>) -> Result<(), PdfError> {
    if let (Some(w), Some(h)) = (width, height)
        && w.saturating_mul(h) > MAX_IMAGE_PIXELS
    {
        return Err(too_large(format!(
            "an image in it is {w}×{h} px; the limit is {MAX_IMAGE_PIXELS} px"
        )));
    }
    Ok(())
}

/// Decoded size of `data` after the compressing `stages`, at most `MAX_STREAM_DECODED + 1`.
/// The text encodings before a compression are undone (they only shrink); everything after
/// the last compression, and from the first image codec on, is not measured.
fn decoded_size(stages: &[Stage], data: &[u8]) -> Result<u64, PdfError> {
    let Some(last) = stages.iter().rposition(|s| s.compresses()) else {
        return Ok(0);
    };
    let limit = MAX_STREAM_DECODED + 1;
    let mut buf = std::borrow::Cow::Borrowed(data);
    for (i, stage) in stages.iter().enumerate().take(last + 1) {
        let keep = i < last;
        let next = match stage {
            Stage::Hex => ascii_hex(&buf),
            Stage::A85 => ascii85(&buf),
            Stage::Flate | Stage::Lzw | Stage::RunLength => {
                let mut sink = Sink::new(keep, limit);
                match stage {
                    Stage::Flate => flate(&buf, &mut sink),
                    // `EarlyChange` is not read here: count both ways, keep the larger.
                    Stage::Lzw => {
                        let mut other = Sink::new(keep, limit);
                        lzw(&buf, false, &mut other);
                        lzw(&buf, true, &mut sink);
                        if other.count > sink.count {
                            sink = other;
                        }
                    }
                    _ => run_length(&buf, &mut sink),
                }
                if !keep || sink.count >= limit {
                    return Ok(sink.count);
                }
                sink.out
            }
            Stage::Other => return Ok(0),
        };
        buf = std::borrow::Cow::Owned(next);
    }
    Ok(0)
}

/// Where a decoder writes: a counter that keeps the bytes only when asked to.
#[derive(Debug)]
struct Sink {
    keep: bool,
    limit: u64,
    count: u64,
    out: Vec<u8>,
}

impl Sink {
    fn new(keep: bool, limit: u64) -> Self {
        Self {
            keep,
            limit,
            count: 0,
            out: Vec::new(),
        }
    }

    fn full(&self) -> bool {
        self.count >= self.limit
    }

    fn write(&mut self, bytes: &[u8]) {
        self.count += bytes.len() as u64;
        if self.keep && !self.full() {
            self.out.extend_from_slice(bytes);
        }
    }

    /// `n` copies of `byte`, or `n` bytes the caller does not have at hand (`keep` false).
    fn repeat(&mut self, byte: u8, n: u64) {
        self.count += n;
        if self.keep && !self.full() {
            self.out.extend(std::iter::repeat_n(byte, n as usize));
        }
    }
}

fn flate(data: &[u8], sink: &mut Sink) {
    // The same choice hayro makes: zlib when the header says so, else raw deflate.
    let zlib = matches!(data, [cmf, flg, ..]
        if cmf & 0x0f == 8 && (u16::from(*cmf) << 8 | u16::from(*flg)) % 31 == 0 && flg & 0x20 == 0);
    let mut state = InflateState::new_boxed(if zlib {
        DataFormat::ZLibIgnoreChecksum
    } else {
        DataFormat::Raw
    });
    let mut out = vec![0u8; 64 * 1024];
    let mut input = data;
    loop {
        let r = inflate(&mut state, input, &mut out, MZFlush::None);
        input = input.get(r.bytes_consumed..).unwrap_or_default();
        sink.write(out.get(..r.bytes_written).unwrap_or_default());
        let more = matches!(r.status, Ok(MZStatus::Ok));
        if !more || sink.full() || (r.bytes_consumed == 0 && r.bytes_written == 0) {
            return;
        }
    }
}

/// LZW as PDF uses it, keeping each table entry as a length, its prefix entry and its first
/// and last byte instead of its bytes. `early` is the `EarlyChange` of the stream.
fn lzw(data: &[u8], early: bool, sink: &mut Sink) {
    const CLEAR: usize = 256;
    const END: usize = 257;
    const MAX_ENTRIES: usize = 4096;
    #[derive(Clone, Copy)]
    struct Entry {
        len: u32,
        prefix: Option<usize>,
        first: u8,
        last: u8,
    }
    // Entries 256 and 257 are the two control codes.
    let fresh = || -> Vec<Entry> {
        (0..=255u8)
            .map(|b| Entry {
                len: 1,
                prefix: None,
                first: b,
                last: b,
            })
            .chain(
                [Entry {
                    len: 0,
                    prefix: None,
                    first: 0,
                    last: 0,
                }; 2],
            )
            .collect()
    };
    // The bytes of an entry, for a sink that keeps them.
    let spell = |table: &[Entry], mut i: usize| {
        let mut v = Vec::new();
        while let Some(e) = table.get(i) {
            v.push(e.last);
            match e.prefix {
                Some(p) => i = p,
                None => break,
            }
        }
        v.reverse();
        v
    };
    let mut table = fresh();
    let mut bits = 0u64;
    let mut prev: Option<usize> = None;
    let total_bits = data.len() as u64 * 8;
    loop {
        let width = match table.len() + usize::from(early) {
            n if n >= 2048 => 12,
            n if n >= 1024 => 11,
            n if n >= 512 => 10,
            _ => 9,
        };
        if bits + width > total_bits || sink.full() {
            return;
        }
        let mut code = 0usize;
        for _ in 0..width {
            let byte = data.get((bits / 8) as usize).copied().unwrap_or_default();
            code = code << 1 | usize::from(byte >> (7 - bits % 8) & 1);
            bits += 1;
        }
        let entry = match code {
            CLEAR => {
                table = fresh();
                prev = None;
                continue;
            }
            END => return,
            new if new < table.len() => {
                let Some(&e) = table.get(new).filter(|e| e.len > 0) else {
                    return;
                };
                if let Some(p) = prev
                    && table.len() < MAX_ENTRIES
                    && let Some(&pe) = table.get(p)
                {
                    table.push(Entry {
                        len: pe.len + 1,
                        prefix: Some(p),
                        first: pe.first,
                        last: e.first,
                    });
                }
                e
            }
            new if new == table.len() && table.len() < MAX_ENTRIES => {
                let Some(&pe) = prev.and_then(|p| table.get(p)) else {
                    return;
                };
                let e = Entry {
                    len: pe.len + 1,
                    prefix: prev,
                    first: pe.first,
                    last: pe.first,
                };
                table.push(e);
                e
            }
            _ => return,
        };
        if sink.keep {
            sink.write(&spell(&table, code));
        } else {
            sink.repeat(0, u64::from(entry.len));
        }
        prev = Some(code);
    }
}

fn run_length(data: &[u8], sink: &mut Sink) {
    let mut i = 0;
    while let Some(&n) = data.get(i) {
        if sink.full() {
            return;
        }
        match n {
            128 => return,
            0..=127 => {
                let end = (i + 2 + usize::from(n)).min(data.len());
                sink.write(data.get(i + 1..end).unwrap_or_default());
                i = end;
            }
            _ => {
                let Some(&b) = data.get(i + 1) else { return };
                sink.repeat(b, 257 - u64::from(n));
                i += 2;
            }
        }
    }
}

fn ascii_hex(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 2);
    let mut high: Option<u8> = None;
    for &c in data {
        let v = match c {
            b'>' => break,
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            _ => continue,
        };
        match high.take() {
            Some(h) => out.push(h << 4 | v),
            None => high = Some(v),
        }
    }
    if let Some(h) = high {
        out.push(h << 4);
    }
    out
}

fn ascii85(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut group = [0u8; 5];
    let mut n = 0;
    let flush = |group: &[u8; 5], n: usize, out: &mut Vec<u8>| {
        let mut v: u32 = 0;
        for (i, &c) in group.iter().enumerate() {
            let d = if i < n { c } else { 84 };
            v = v.wrapping_mul(85).wrapping_add(u32::from(d));
        }
        out.extend_from_slice(
            v.to_be_bytes()
                .get(..n.saturating_sub(1))
                .unwrap_or_default(),
        );
    };
    for &c in data {
        match c {
            b'~' => break,
            b'z' if n == 0 => out.extend_from_slice(&[0; 4]),
            b'!'..=b'u' => {
                if let Some(slot) = group.get_mut(n) {
                    *slot = c - b'!';
                }
                n += 1;
                if n == 5 {
                    flush(&group, 5, &mut out);
                    n = 0;
                }
            }
            _ => {}
        }
    }
    if n > 1 {
        flush(&group, n, &mut out);
    }
    out
}

/// The scan of the raw bytes, before hayro reads the file.
pub fn check_bytes(bytes: &[u8]) -> Result<(), PdfError> {
    let mut budget = Budget::default();
    let mut from = 0;
    while let Some(at) = find(bytes, b"stream", from) {
        from = at + 6;
        // A stream starts after the `>>` of its dictionary; this also skips `endstream`.
        let before = bytes.get(..at).unwrap_or_default();
        if !before.trim_ascii_end().ends_with(b">>") {
            continue;
        }
        let start = match bytes.get(at + 6..at + 8) {
            Some([b'\r', b'\n', ..]) => at + 8,
            Some([b'\n' | b'\r', ..]) => at + 7,
            _ => continue,
        };
        let end = find(bytes, b"endstream", start).unwrap_or(bytes.len());
        // The dictionary: from the `obj` before it, or at most 4 KiB back.
        let dict_from =
            rfind(before, b"obj", at.saturating_sub(64 * 1024)).unwrap_or(at.saturating_sub(4096));
        let dict = bytes.get(dict_from..at).unwrap_or_default();
        if contains(dict, b"/Image") {
            check_image(int_after(dict, b"/Width"), int_after(dict, b"/Height"))?;
        }
        let stages = raw_filters(dict);
        budget.stream(&stages, bytes.get(start..end).unwrap_or_default())?;
        from = end.max(from);
    }
    Ok(())
}

/// The pass over the objects hayro found, with decrypted data and resolved filters.
pub fn check_objects(pdf: &Pdf) -> Result<(), PdfError> {
    let mut budget = Budget::default();
    for obj in pdf.objects() {
        let Object::Stream(s) = obj else { continue };
        let dict = s.dict();
        if dict.get::<Name<'_>>(SUBTYPE).as_deref() == Some(IMAGE) {
            check_image(
                dict.get::<u32>(WIDTH).map(u64::from),
                dict.get::<u32>(HEIGHT).map(u64::from),
            )?;
        }
        let stages: Vec<Stage> = s
            .filters()
            .into_iter()
            .filter(|f| *f != Filter::Crypt)
            .map(Stage::from_filter)
            .collect();
        if stages.iter().any(|s| s.compresses()) {
            budget.stream(&stages, &s.raw_data())?;
        }
    }
    Ok(())
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

fn rfind(hay: &[u8], needle: &[u8], not_before: usize) -> Option<usize> {
    hay.get(not_before..)?
        .windows(needle.len())
        .rposition(|w| w == needle)
        .map(|i| i + not_before)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    find(hay, needle, 0).is_some()
}

/// The integer after `key` (a direct value; a reference is read as its object number,
/// which only makes the check stricter).
fn int_after(dict: &[u8], key: &[u8]) -> Option<u64> {
    let at = find(dict, key, 0)? + key.len();
    let rest = dict.get(at..)?;
    // `/Width` must not be the start of a longer name.
    if rest.first().is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    let digits: Vec<u8> = rest
        .iter()
        .copied()
        .skip_while(u8::is_ascii_whitespace)
        .take_while(u8::is_ascii_digit)
        .take(19)
        .collect();
    std::str::from_utf8(&digits).ok()?.parse().ok()
}

/// The `/Filter` names of a raw dictionary; a filter given by reference reads as Flate
/// when the data looks like zlib, which `check_objects` then measures properly.
fn raw_filters(dict: &[u8]) -> Vec<Stage> {
    let Some(at) = find(dict, b"/Filter", 0) else {
        return Vec::new();
    };
    let rest = dict.get(at + 7..).unwrap_or_default().trim_ascii_start();
    let names: &[u8] = match rest.first() {
        Some(b'[') => {
            let close = rest.iter().position(|&c| c == b']').unwrap_or(rest.len());
            rest.get(1..close).unwrap_or_default()
        }
        Some(b'/') => {
            let len = rest
                .iter()
                .skip(1)
                .position(|c| c.is_ascii_whitespace() || b"/<>[]()%".contains(c))
                .map_or(rest.len(), |n| n + 1);
            rest.get(..len).unwrap_or_default()
        }
        _ => return vec![Stage::Flate],
    };
    names
        .split(|&c| c == b'/' || c.is_ascii_whitespace())
        .filter(|n| !n.is_empty())
        .map(Stage::from_name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lzw_count(data: &[u8]) -> (u64, Vec<u8>) {
        let mut sink = Sink::new(true, u64::MAX);
        lzw(data, true, &mut sink);
        (sink.count, sink.out)
    }

    #[test]
    fn lzw_matches_the_spec_example() {
        // PDF 32000-1 §7.4.4.2: "-----A---B" encodes as 80 0B 60 50 22 0C 0C 85 01.
        let (n, out) = lzw_count(&[0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01]);
        assert_eq!(out, b"-----A---B");
        assert_eq!(n, 10);
    }

    #[test]
    fn text_encodings_and_run_length() {
        assert_eq!(ascii_hex(b"48 65 6c6C 6f>"), b"Hello");
        assert_eq!(ascii_hex(b"4>"), [0x40]);
        assert_eq!(ascii85(b"87cURD]j7BEbo7~>"), b"Hello world");
        assert_eq!(ascii85(b"z~>"), [0; 4]);
        let mut sink = Sink::new(true, u64::MAX);
        run_length(&[4, 10, 11, 12, 13, 14, 253, 3, 128], &mut sink);
        assert_eq!(sink.out, [10, 11, 12, 13, 14, 3, 3, 3, 3]);
    }

    #[test]
    fn filters_of_a_raw_dictionary() {
        use Stage::*;
        assert_eq!(
            raw_filters(b"<< /Length 5 /Filter /FlateDecode >>"),
            [Flate]
        );
        assert_eq!(raw_filters(b"<</Filter/Fl/Length 5>>"), [Flate]);
        assert_eq!(
            raw_filters(b"<< /Filter [/ASCII85Decode /LZWDecode] >>"),
            [A85, Lzw]
        );
        assert_eq!(raw_filters(b"<< /Filter [/AHx/RL] >>"), [Hex, RunLength]);
        assert_eq!(raw_filters(b"<< /Filter /DCTDecode >>"), [Other]);
        assert_eq!(raw_filters(b"<< /Filter 7 0 R >>"), [Flate]);
        assert!(raw_filters(b"<< /Length 5 >>").is_empty());
        assert_eq!(
            int_after(b"<< /Width 640 /Height 480 >>", b"/Width"),
            Some(640)
        );
        assert_eq!(int_after(b"<< /Widths [1 2] >>", b"/Width"), None);
    }

    #[test]
    fn a_hex_wrapped_stream_is_measured_through_its_compression() {
        // "AAAAAAAA" as a run, then hex.
        let hex = b"F941 80>";
        assert_eq!(decoded_size(&[Stage::Hex, Stage::RunLength], hex), Ok(8));
        assert_eq!(decoded_size(&[Stage::Other, Stage::Flate], hex), Ok(0));
        assert_eq!(decoded_size(&[Stage::Hex], hex), Ok(0));
    }
}
