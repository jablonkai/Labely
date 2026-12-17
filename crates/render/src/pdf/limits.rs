//! How much a PDF decodes to, checked before hayro decodes it (ADR-0053).
//!
//! A 32 MiB file can hold a Flate stream that inflates to 32 GB, and hayro decodes every
//! stream it needs into memory without a limit. So the streams of the file are measured
//! first, with fixed-size buffers: the compressed ones are inflated and only counted, and
//! image streams are checked by their declared size. Two passes: a scan of the raw bytes
//! runs before hayro parses anything (the cross-reference and object streams it reads while
//! loading), and a pass over hayro's objects sees what the scan cannot (encrypted streams,
//! filters given by reference).

use std::collections::BTreeMap;

use hayro::hayro_syntax::object::dict::keys::{F, FILTER, HEIGHT, IMAGE, LENGTH, SUBTYPE, WIDTH};
use hayro::hayro_syntax::object::{Array, Dict, FromBytes, MaybeRef, Name, Object};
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

/// Longest dictionary the raw scan reads.
const MAX_DICT: usize = 64 * 1024;
/// Most bytes the raw scan may go over, counting the ones it reads again.
const MAX_SCAN_WORK: u64 = 4 * 1024 * 1024 * 1024;
/// More `<` than this in a row nest deeper than hayro reads (512 dictionaries).
const MAX_OPENING: usize = 2 * 512 + 2;

/// One decoding step of a stream.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Hex,
    A85,
    Flate,
    Lzw,
    RunLength,
    /// An image codec or encryption: measuring ends here.
    Other,
}

impl Stage {
    fn compresses(self) -> bool {
        matches!(self, Self::Flate | Self::Lzw | Self::RunLength)
    }

    /// `None` for the names hayro passes over: unknown ones, and `Crypt`.
    fn from_name(name: &[u8]) -> Option<Self> {
        Some(match name {
            b"ASCIIHexDecode" | b"AHx" => Self::Hex,
            b"ASCII85Decode" | b"A85" => Self::A85,
            b"FlateDecode" | b"Fl" => Self::Flate,
            b"LZWDecode" | b"LZW" => Self::Lzw,
            b"RunLengthDecode" | b"RL" => Self::RunLength,
            b"DCTDecode" | b"DCT" | b"CCITTFaxDecode" | b"CCF" | b"JBIG2Decode" | b"JPXDecode" => {
                Self::Other
            }
            _ => return None,
        })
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
        self.add(decoded_size(stages, data)?)
    }

    fn add(&mut self, size: u64) -> Result<(), PdfError> {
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

fn check_image_dict(dict: &Dict<'_>) -> Result<(), PdfError> {
    if dict.get::<Name<'_>>(SUBTYPE).as_deref() == Some(IMAGE) {
        check_image(
            dict.get::<u32>(WIDTH).map(u64::from),
            dict.get::<u32>(HEIGHT).map(u64::from),
        )?;
    }
    Ok(())
}

/// Decoded size of `data` after the compressing `stages`, at most `MAX_STREAM_DECODED + 1`.
/// The text encodings are undone on the way; ASCII85 can also grow its data four times (`z`).
/// What follows the last stage that grows its data, and everything from the first image codec
/// on, is not measured. No step keeps more than the limit.
fn decoded_size(stages: &[Stage], data: &[u8]) -> Result<u64, PdfError> {
    let stages = stages
        .split(|s| *s == Stage::Other)
        .next()
        .unwrap_or(stages);
    if !stages.iter().any(|s| s.compresses()) {
        return Ok(0);
    }
    let grows = |s: &Stage| s.compresses() || *s == Stage::A85;
    let Some(last) = stages.iter().rposition(grows) else {
        return Ok(0);
    };
    let limit = MAX_STREAM_DECODED + 1;
    let mut buf = std::borrow::Cow::Borrowed(data);
    for (i, stage) in stages.iter().enumerate().take(last + 1) {
        let keep = i < last;
        let next = match stage {
            Stage::Hex => ascii_hex(&buf),
            Stage::A85 | Stage::Flate | Stage::Lzw | Stage::RunLength => {
                let mut sink = Sink::new(keep, limit);
                match stage {
                    Stage::A85 => ascii85(&buf, &mut sink),
                    Stage::Flate => flate(&buf, &mut sink),
                    // `EarlyChange` is not read here: count both ways, then keep the larger.
                    Stage::Lzw => {
                        let [late, early] = [false, true].map(|early| {
                            let mut counted = Sink::new(false, limit);
                            lzw(&buf, early, &mut counted);
                            counted
                        });
                        let early_wins = early.count >= late.count;
                        if keep && !early.full() && !late.full() {
                            lzw(&buf, early_wins, &mut sink);
                        } else {
                            sink = if early_wins { early } else { late };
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

fn ascii85(data: &[u8], sink: &mut Sink) {
    let mut group = [0u8; 5];
    let mut n = 0;
    let flush = |group: &[u8; 5], n: usize, sink: &mut Sink| {
        let mut v: u32 = 0;
        for (i, &c) in group.iter().enumerate() {
            let d = if i < n { c } else { 84 };
            v = v.wrapping_mul(85).wrapping_add(u32::from(d));
        }
        sink.write(
            v.to_be_bytes()
                .get(..n.saturating_sub(1))
                .unwrap_or_default(),
        );
    };
    for &c in data {
        if sink.full() {
            return;
        }
        match c {
            b'~' => break,
            b'z' if n == 0 => sink.write(&[0; 4]),
            b'!'..=b'u' => {
                if let Some(slot) = group.get_mut(n) {
                    *slot = c - b'!';
                }
                n += 1;
                if n == 5 {
                    flush(&group, 5, sink);
                    n = 0;
                }
            }
            _ => {}
        }
    }
    if n > 1 {
        flush(&group, n, sink);
    }
}

/// What the dictionaries before one `stream` keyword say about it.
#[derive(Debug, Default)]
struct RawStream {
    filters: Vec<Vec<Stage>>,
    length: usize,
}

/// The scan of the raw bytes, before hayro reads the file.
///
/// The cross-reference table can point anywhere, also into a string or the data of another
/// stream, so every `<<` is tried as the start of a stream dictionary, with hayro's own parser.
pub fn check_bytes(bytes: &[u8]) -> Result<(), PdfError> {
    let mut budget = Budget::default();
    let mut work = 0u64;
    // By the position of the `stream` keyword.
    let mut streams: BTreeMap<usize, RawStream> = BTreeMap::new();
    let mut object_dict = None;
    // An object starts with a dictionary too long to read: any later stream may be its own.
    let mut unread_dict = false;
    let mut endstream = 0;
    let mut at = 0;
    while let Some(&c) = bytes.get(at) {
        let rest = bytes.get(at..).unwrap_or_default();
        let window = rest.get(..MAX_DICT).unwrap_or(rest);
        if c == b'o' && rest.starts_with(b"obj") {
            let gap = trivia(window.get(3..).unwrap_or_default());
            spend(&mut work, gap)?;
            object_dict = Some(at + 3 + gap);
        } else if c == b'<' && rest.starts_with(b"<<") {
            let opening = rest.iter().take_while(|&&c| c == b'<').count();
            if opening > MAX_OPENING {
                at += opening - MAX_OPENING;
                continue;
            }
            if let Some(dict) = Dict::from_bytes(window) {
                let len = dict.data().len();
                let gap = trivia(window.get(len..).unwrap_or_default());
                spend(&mut work, len + gap)?;
                let keyword = at + len + gap;
                if stream_start(bytes, keyword).is_some() {
                    check_image_dict(&dict)?;
                    let s = streams.entry(keyword).or_default();
                    for f in raw_filters(&dict) {
                        if !s.filters.contains(&f) {
                            s.filters.push(f);
                        }
                    }
                    let length = dict.get::<u32>(LENGTH).unwrap_or_default() as usize;
                    s.length = s.length.max(length);
                }
            } else {
                spend(&mut work, window.len())?;
                unread_dict |= object_dict == Some(at) && window.len() < rest.len();
            }
        } else if c == b's'
            && let Some(start) = stream_start(bytes, at)
        {
            let known = streams.remove(&at);
            let guess = unread_dict || known.is_none();
            let mut s = known.unwrap_or_default();
            if guess {
                s.filters.extend(guesses());
            }
            if endstream < start {
                endstream = find(bytes, b"endstream", start).unwrap_or(bytes.len());
            }
            // As hayro does: `/Length` when `endstream` follows it, else up to `endstream`.
            let by_length = start.saturating_add(s.length);
            let end = match bytes.get(by_length..) {
                Some(after) if by_length > endstream && ends_stream(after) => by_length,
                _ => endstream,
            };
            let data = bytes.get(start..end).unwrap_or_default();
            let mut size = 0;
            for stages in &s.filters {
                let n = decoded_size(stages, data)?;
                spend(&mut work, data.len())?;
                spend(&mut work, n as usize)?;
                size = size.max(n);
            }
            budget.add(size)?;
        }
        at += 1;
    }
    Ok(())
}

fn spend(work: &mut u64, n: usize) -> Result<(), PdfError> {
    *work += n as u64;
    if *work > MAX_SCAN_WORK {
        return Err(too_large(
            "its structure takes too long to check".to_owned(),
        ));
    }
    Ok(())
}

fn is_space(c: u8) -> bool {
    matches!(c, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

/// Length of the white space and comments `data` starts with.
fn trivia(data: &[u8]) -> usize {
    let mut comment = false;
    data.iter()
        .position(|&c| {
            comment = if comment {
                !matches!(c, b'\n' | b'\r')
            } else {
                c == b'%'
            };
            !comment && !is_space(c)
        })
        .unwrap_or(data.len())
}

/// Where the data starts when there is a `stream` keyword at `at`.
fn stream_start(bytes: &[u8], at: usize) -> Option<usize> {
    let rest = bytes.get(at..)?.strip_prefix(b"stream")?;
    // Not `endstream`, nor a part of another word.
    let before = *bytes.get(at.checked_sub(1)?)?;
    if before != b'>' && !is_space(before) {
        return None;
    }
    let blanks = rest
        .iter()
        .take_while(|c| matches!(c, b' ' | b'\t'))
        .count();
    let eol = match rest.get(blanks..)? {
        [b'\r', b'\n', ..] => 2,
        [b'\n' | b'\r', ..] => 1,
        _ => return None,
    };
    Some(at + 6 + blanks + eol)
}

fn ends_stream(after: &[u8]) -> bool {
    let gap = after.iter().take_while(|&&c| is_space(c)).count();
    after
        .get(gap..)
        .is_some_and(|r| r.starts_with(b"endstream"))
}

/// The pass over the objects hayro found, with decrypted data and resolved filters.
pub fn check_objects(pdf: &Pdf) -> Result<(), PdfError> {
    let mut budget = Budget::default();
    for obj in pdf.objects() {
        let Object::Stream(s) = obj else { continue };
        let dict = s.dict();
        check_image_dict(dict)?;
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

/// The filter chains a raw dictionary may give its stream: one for each of `/Filter` and `/F`
/// (hayro reads both), and all the [`guesses`] when a filter is given by reference, which
/// cannot be followed yet.
fn raw_filters(dict: &Dict<'_>) -> Vec<Vec<Stage>> {
    let mut chains = Vec::new();
    for key in [FILTER, F] {
        let items = match dict.get_raw::<Object<'_>>(key) {
            Some(MaybeRef::NotRef(Object::Array(a))) => Array::raw_iter(&a).collect(),
            Some(item) => vec![item],
            None => continue,
        };
        if items.iter().any(|i| i.as_obj_ref().is_some()) {
            chains.extend(guesses());
            continue;
        }
        chains.push(
            items
                .into_iter()
                .filter_map(|i| match i {
                    MaybeRef::NotRef(Object::Name(n)) => Stage::from_name(&n),
                    _ => None,
                })
                .collect(),
        );
    }
    chains
}

/// The chains to try on a stream whose filters cannot be read. Data that is not in such a
/// format decodes to little or nothing.
fn guesses() -> impl Iterator<Item = Vec<Stage>> {
    [Stage::Flate, Stage::Lzw, Stage::RunLength]
        .into_iter()
        .flat_map(|s| [vec![s], vec![Stage::Hex, s], vec![Stage::A85, s]])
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
        for (text, want) in [
            (&b"87cURD]j7BEbo7~>"[..], &b"Hello world"[..]),
            (b"z~>", &[0; 4]),
        ] {
            let mut sink = Sink::new(true, u64::MAX);
            ascii85(text, &mut sink);
            assert_eq!(sink.out, want);
        }
        let mut sink = Sink::new(true, u64::MAX);
        run_length(&[4, 10, 11, 12, 13, 14, 253, 3, 128], &mut sink);
        assert_eq!(sink.out, [10, 11, 12, 13, 14, 3, 3, 3, 3]);
    }

    #[test]
    fn filters_of_a_raw_dictionary() {
        use Stage::*;
        let chains = |d: &[u8]| raw_filters(&Dict::from_bytes(d).expect("a dictionary"));
        for (dict, want) in [
            (&b"<< /Length 5 /Filter /FlateDecode >>"[..], vec![Flate]),
            (b"<</Filter/Fl/Length 5>>", vec![Flate]),
            (b"<</F/Fl>>", vec![Flate]),
            (b"<< /Filter [/ASCII85Decode /LZWDecode] >>", vec![A85, Lzw]),
            (b"<< /Filter [/AHx/RL] >>", vec![Hex, RunLength]),
            (b"<< /Filter /DCTDecode >>", vec![Other]),
            // Escapes, comments, strings, and names hayro passes over.
            (b"<< /Fi#6cter /Fl#61teDecode >>", vec![Flate]),
            (b"<< /Filter %/DCTDecode\n/Fl >>", vec![Flate]),
            (b"<< /A (/Filter /DCTDecode) /Filter /Fl >>", vec![Flate]),
            (b"<< /Filter [/Crypt /Nope /Fl] >>", vec![Flate]),
        ] {
            assert_eq!(chains(dict), [want], "{}", String::from_utf8_lossy(dict));
        }
        for by_ref in [&b"<< /Filter 7 0 R >>"[..], b"<< /Filter [7 0 R] >>"] {
            assert!(chains(by_ref).contains(&vec![Flate]));
        }
        assert!(chains(b"<< /Length 5 >>").is_empty());
    }

    /// Raw bytes with one stream of `dict` (from its `<<` to before `stream`) and `data`.
    fn raw(dict: &str, data: &[u8]) -> Vec<u8> {
        let mut v = format!("%PDF-1.5\n1 0 obj\n{dict}stream\n").into_bytes();
        v.extend(data);
        v.extend(b"\nendstream\nendobj\n");
        v
    }

    fn bomb() -> Vec<u8> {
        let zeros = vec![0; (MAX_STREAM_DECODED + 1024) as usize];
        miniz_oxide::deflate::compress_to_vec_zlib(&zeros, 6)
    }

    #[test]
    fn the_raw_scan_finds_disguised_bombs() {
        let bomb = bomb();
        let pad = " ".repeat(MAX_DICT);
        for dict in [
            "<< /Filter /FlateDecode >>\n".to_owned(),
            "<< /Filter /Fl#61teDecode >>\n".to_owned(),
            "<< /#46ilter [/#46l] >>\n".to_owned(),
            "<< /F /Fl >>\n".to_owned(),
            "<< /Filter [/Nope /Fl] >>\n".to_owned(),
            "<< /T (/Filter /DCTDecode) /Filter /Fl >>\n".to_owned(),
            "<< %/Filter /DCTDecode\n/Filter /Fl >>\n".to_owned(),
            "<< /Filter %\n/Fl >> % a comment\n".to_owned(),
            // Strings that look like the start of an object or like a whole stream.
            "<< /Filter /Fl /T (1 0 obj <<) >>\n".to_owned(),
            "<< /Filter /Fl /T (<<>>stream\n) >>\n".to_owned(),
            // Longer than the scan reads, without and with a decoy.
            format!("<< /Filter /Fl {pad} >>\n"),
            format!("<< /Filter /Fl {pad} /T (<<) >>\n"),
        ] {
            let name = dict.replace(&pad, "[pad]");
            assert!(
                matches!(check_bytes(&raw(&dict, &bomb)), Err(PdfError::TooLarge(_))),
                "{name}"
            );
        }
        // Blanks after the keyword.
        let mut blanks = b"1 0 obj << /Filter /Fl >> stream \t\r\n".to_vec();
        blanks.extend(&bomb);
        assert!(matches!(check_bytes(&blanks), Err(PdfError::TooLarge(_))));
    }

    #[test]
    fn the_raw_scan_reads_past_an_endstream_inside_the_length() {
        // A stored block that holds the keyword, then the bomb.
        let word = b"\nendstream\n";
        let n = word.len() as u16;
        let mut data = vec![0];
        data.extend(n.to_le_bytes());
        data.extend((!n).to_le_bytes());
        data.extend(word);
        data.extend(bomb().get(2..).unwrap_or_default());
        let dict = format!("<< /Filter /Fl /Length {} >>\n", data.len());
        assert!(matches!(
            check_bytes(&raw(&dict, &data)),
            Err(PdfError::TooLarge(_))
        ));
    }

    #[test]
    fn the_raw_scan_passes_ordinary_data() {
        let noise: Vec<u8> = (0..1u32 << 20)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        for dict in [
            "<< /Length 7 0 R >>\n",
            "<< /Filter /DCTDecode >>\n",
            "<< /Filter 7 0 R >>\n",
            "",
        ] {
            assert_eq!(check_bytes(&raw(dict, &noise)), Ok(()), "{dict}");
        }
        // An uncompressed picture of the gray `<`.
        assert_eq!(check_bytes(&raw("<< >>\n", &vec![b'<'; 4 << 20])), Ok(()));
    }

    #[test]
    fn an_ascii85_stage_is_held_to_the_limit() {
        // Runs of `z`, each four bytes: past the limit before and after the next stage.
        let mut sink = Sink::new(true, 1000);
        ascii85(&[b'z'; 4000], &mut sink);
        assert_eq!((sink.count, sink.out.len()), (1000, 996));

        let zs = vec![b'z'; (MAX_STREAM_DECODED / 4 + 1) as usize];
        let flate = miniz_oxide::deflate::compress_to_vec_zlib(&zs, 6);
        for stages in [
            &[Stage::Flate, Stage::A85][..],
            &[Stage::Flate, Stage::A85, Stage::RunLength],
        ] {
            let size = decoded_size(stages, &flate);
            assert!(size.is_ok_and(|n| n > MAX_STREAM_DECODED), "{stages:?}");
        }
        // 2 bytes of `z` are 8 decoded ones.
        let small = miniz_oxide::deflate::compress_to_vec_zlib(b"zz", 6);
        assert_eq!(decoded_size(&[Stage::Flate, Stage::A85], &small), Ok(8));
        // An image codec ends the measuring, not what was measured before it.
        let stages = [Stage::Flate, Stage::Other, Stage::A85];
        assert_eq!(decoded_size(&stages, &small), Ok(2));
    }

    #[test]
    fn an_lzw_stage_before_another_keeps_its_data() {
        // "-----A---B" (PDF 32000-1 §7.4.4.2), read as a run: 45 is 46 literal bytes.
        let data = [0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01];
        assert_eq!(decoded_size(&[Stage::Lzw], &data), Ok(10));
        assert_eq!(decoded_size(&[Stage::Lzw, Stage::RunLength], &data), Ok(9));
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
