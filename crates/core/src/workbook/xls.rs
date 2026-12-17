//! Bounds what `calamine` builds from an .xls file before it opens it.
//!
//! `calamine` copies a shared string into every cell that names it, and spells out a shared
//! formula for every cell of its range, so a few bytes per cell can ask for gigabytes. The
//! strings are counted here; the formulas, which Labely does not read, are blanked.

use std::borrow::Cow;
use std::io::{Cursor, Read, Seek, Write};
use std::ops::Range;

use cfb::CompoundFile;

use super::{MAX_CELLS, too_large, too_much_text, unreadable};
use crate::command::CommandError;

const FORMULA: u16 = 0x0006;
const EOF: u16 = 0x000A;
const DEFINED_NAME: u16 = 0x0018;
const CONTINUE: u16 = 0x003C;
const BOUND_SHEET: u16 = 0x0085;
const RICH_STRING: u16 = 0x00D6;
const SHARED_STRINGS: u16 = 0x00FC;
const LABEL_SHARED: u16 = 0x00FD;
const LABEL: u16 = 0x0204;
const FORMULA_STRING: u16 = 0x0207;
const BOF: u16 = 0x0809;
/// A record type that `calamine` passes over.
const IGNORED: u16 = 0xFFFF;

/// Where the length and the tokens of a formula start in its record.
const FORMULA_TOKENS: usize = 20;
/// A formula of one token, the missing argument, which reads as an empty text.
const BLANK_FORMULA: [u8; 3] = [1, 0, 0x16];

/// The file to give to `calamine`: `bytes`, or a copy without its formulas.
pub(super) fn bounded(bytes: &[u8], max_text: usize) -> Result<Cow<'_, [u8]>, CommandError> {
    let mut file = CompoundFile::open(Cursor::new(bytes)).map_err(unreadable)?;
    let (name, mut stream) = read_stream(&mut file)?;
    if !check(&mut stream, max_text)? {
        return Ok(Cow::Borrowed(bytes));
    }
    let mut file = CompoundFile::open(Cursor::new(bytes.to_vec())).map_err(unreadable)?;
    let mut out = file.open_stream(name).map_err(unreadable)?;
    out.write_all(&stream).map_err(unreadable)?;
    out.flush().map_err(unreadable)?;
    drop(out);
    // Records that overlap read differently once one of them is blanked.
    let (_, mut stream) = read_stream(&mut file)?;
    if check(&mut stream, max_text)? {
        return Err(unreadable("its sheets overlap"));
    }
    Ok(Cow::Owned(file.into_inner().into_inner()))
}

/// The workbook stream, chosen as `calamine` does.
fn read_stream<F: Read + Seek>(
    file: &mut CompoundFile<F>,
) -> Result<(&'static str, Vec<u8>), CommandError> {
    let (name, mut stream) = match file.open_stream("Workbook") {
        Ok(s) => ("Workbook", s),
        Err(_) => ("Book", file.open_stream("Book").map_err(unreadable)?),
    };
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).map_err(unreadable)?;
    Ok((name, bytes))
}

/// One record: its type, where it starts, its data, and that of the `Continue` records after it.
struct Record {
    typ: u16,
    start: usize,
    data: Range<usize>,
    more: Vec<Range<usize>>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The record at `at`, which moves past it. `None` at the end and where `calamine` fails.
fn next_record(stream: &[u8], at: &mut usize) -> Option<Record> {
    let header = |at: usize| -> Option<(u16, Range<usize>)> {
        let data = at.checked_add(4)?;
        let end = data + usize::from(u16_at(stream, at + 2)?);
        (end <= stream.len()).then_some((u16_at(stream, at)?, data..end))
    };
    let start = *at;
    let (typ, data) = header(start)?;
    *at = data.end;
    let mut more = Vec::new();
    while let Some((CONTINUE, data)) = header(*at) {
        *at = data.end;
        more.push(data);
    }
    Some(Record {
        typ,
        start,
        data,
        more,
    })
}

/// Walk the records as `calamine` does. Refuses cells with more than `max_text` bytes of text
/// in all sheets together, and blanks the formulas and the names they use. Returns whether
/// there were any to blank.
fn check(stream: &mut [u8], max_text: usize) -> Result<bool, CommandError> {
    let mut changed = false;
    let mut sheets = Vec::new();
    let mut strings = Vec::new();
    let mut at = 0;
    while let Some(r) = next_record(stream, &mut at) {
        match r.typ {
            DEFINED_NAME => {
                if let Some(typ) = stream.get_mut(r.start..r.start + 2) {
                    typ.copy_from_slice(&IGNORED.to_le_bytes());
                    changed = true;
                }
            }
            BOUND_SHEET => sheets.extend(u32_at(stream, r.data.start)),
            SHARED_STRINGS => {
                strings = Strings::read(stream, r);
                if strings.len() > MAX_CELLS {
                    return Err(too_large(format!("it has more than {MAX_CELLS} texts")));
                }
            }
            EOF => break,
            _ => {}
        }
    }

    // The sheets of a sound file do not overlap; some writers leave out the end of one.
    let mut steps = stream.len().saturating_mul(4);
    let mut text = 0usize;
    for pos in sheets {
        let mut at = pos as usize;
        let mut in_sheet = false;
        // Charts inside the sheet are skipped.
        let mut depth = 0usize;
        while let Some(r) = next_record(stream, &mut at) {
            steps = steps
                .checked_sub(at - r.start)
                .ok_or_else(|| too_large("its sheets overlap".to_owned()))?;
            match r.typ {
                BOF if in_sheet => depth += 1,
                BOF => in_sheet = true,
                EOF if depth > 0 => depth -= 1,
                EOF => break,
                _ if depth > 0 => {}
                LABEL_SHARED if r.data.len() >= 10 => {
                    let len = u32_at(stream, r.data.start + 6)
                        .and_then(|i| strings.get(i as usize))
                        .copied()
                        .unwrap_or_default();
                    text = text.saturating_add(len as usize);
                }
                LABEL | RICH_STRING | FORMULA_STRING => text = text.saturating_add(r.data.len()),
                FORMULA => {
                    let tokens = stream
                        .get_mut(r.data)
                        .and_then(|d| d.get_mut(FORMULA_TOKENS..FORMULA_TOKENS + 3));
                    if let Some(tokens) = tokens
                        && tokens != BLANK_FORMULA
                    {
                        tokens.copy_from_slice(&BLANK_FORMULA);
                        changed = true;
                    }
                }
                _ => {}
            }
            if text > max_text {
                return Err(too_much_text());
            }
        }
    }
    Ok(changed)
}

/// Reads the lengths of the shared strings, which can run on into `Continue` records.
struct Strings<'a> {
    stream: &'a [u8],
    data: &'a [u8],
    more: std::vec::IntoIter<Range<usize>>,
}

impl<'a> Strings<'a> {
    /// The length in UTF-8 of each string, up to the first one that cannot be read:
    /// `calamine` refuses the file there.
    fn read(stream: &'a [u8], r: Record) -> Vec<u32> {
        let mut lengths = Vec::new();
        // Two counts come first.
        let Some(data) = stream.get(r.data).and_then(|d| d.get(8..)) else {
            return lengths;
        };
        let mut s = Self {
            stream,
            data,
            more: r.more.into_iter(),
        };
        while !s.data.is_empty() || s.next_part() {
            let Some(len) = s.string() else { break };
            lengths.push(len);
        }
        lengths
    }

    fn next_part(&mut self) -> bool {
        let part = self.more.next().and_then(|r| self.stream.get(r));
        self.data = part.unwrap_or_default();
        part.is_some()
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.data.split_at_checked(n)?;
        self.data = rest;
        Some(taken)
    }

    fn string(&mut self) -> Option<u32> {
        if self.data.is_empty() {
            return Some(0);
        }
        let mut chars = usize::from(u16_at(self.take(2)?, 0)?);
        let flags = *self.take(1)?.first()?;
        let mut wide = flags & 1 != 0;
        // Formatting runs of four bytes, and phonetic data.
        let mut skip = 0;
        if flags & 8 != 0 {
            skip += 4 * usize::from(u16_at(self.take(2)?, 0)?);
        }
        if flags & 4 != 0 {
            skip += usize::try_from(u32_at(self.take(4)?, 0)?).ok()?;
        }
        let mut len = 0;
        loop {
            let size = if wide { 2 } else { 1 };
            let n = chars.min(self.data.len() / size);
            len += self
                .take(n * size)?
                .chunks_exact(size)
                .map(|c| match c {
                    [0..0x80] | [0..0x80, 0] => 1,
                    [_] | [_, 0..8] => 2,
                    _ => 3,
                })
                .sum::<u32>();
            chars -= n;
            if chars == 0 {
                break;
            }
            // The rest goes on in the next record, behind its own flags.
            if !self.next_part() {
                return None;
            }
            wide = self.take(1)?.first()? & 1 != 0;
        }
        while skip > 0 {
            if self.data.is_empty() && !self.next_part() {
                return None;
            }
            let n = skip.min(self.data.len());
            self.take(n)?;
            skip -= n;
        }
        Some(len)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{MAX_TEXT_BYTES, read_workbook};
    use super::*;

    fn record(typ: u16, data: &[u8]) -> Vec<u8> {
        let mut v = typ.to_le_bytes().to_vec();
        v.extend((data.len() as u16).to_le_bytes());
        v.extend(data);
        v
    }

    fn le(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// A shared string of one byte per character.
    fn narrow(text: &[u8]) -> Vec<u8> {
        [&le(&[text.len() as u16]), &[0][..], text].concat()
    }

    fn shared(row: u16, column: u16, index: u16) -> Vec<u8> {
        record(LABEL_SHARED, &le(&[row, column, 0, index, 0]))
    }

    /// A formula whose cached value is the number 1.5.
    fn formula(row: u16, column: u16, tokens: &[u8]) -> Vec<u8> {
        let mut data = le(&[row, column, 0]);
        data.extend(1.5f64.to_le_bytes());
        data.extend([0; 6]);
        data.extend((tokens.len() as u16).to_le_bytes());
        data.extend(tokens);
        record(FORMULA, &data)
    }

    /// An .xls file; `globals` are records of the workbook and `sheets` those of each sheet.
    fn xls(globals: &[u8], sheets: &[Vec<u8>]) -> Vec<u8> {
        let bof = record(BOF, &le(&[0x0600, 0x0010, 0, 0]));
        let bound = |pos: usize, n: usize| {
            let mut data = (pos as u32).to_le_bytes().to_vec();
            data.extend([0, 0, 2, 0, b'S', b'1' + n as u8]);
            record(BOUND_SHEET, &data)
        };
        let end = record(EOF, &[]);
        let mut pos = bof.len() + globals.len() + sheets.len() * bound(0, 0).len() + end.len();
        let mut stream = [&bof, globals].concat();
        let mut bodies = Vec::new();
        for (n, records) in sheets.iter().enumerate() {
            stream.extend(bound(pos, n));
            let body = [&bof, &records[..], &end].concat();
            pos += body.len();
            bodies.extend(body);
        }
        stream.extend(end);
        stream.extend(bodies);
        container(&stream)
    }

    fn container(stream: &[u8]) -> Vec<u8> {
        let mut file = CompoundFile::create(Cursor::new(Vec::new())).unwrap();
        let mut out = file.create_stream("Workbook").unwrap();
        out.write_all(stream).unwrap();
        drop(out);
        file.into_inner().into_inner()
    }

    fn error(bytes: &[u8]) -> String {
        read_workbook(bytes, None, 100).unwrap_err().message
    }

    #[test]
    fn a_workbook_reads_the_same_without_its_formulas() {
        // "Árvíz" in wide characters after two narrow ones, split over two records, with
        // formatting runs behind it.
        let mut split = le(&[7]);
        split.extend([8, 1, 0]);
        split.extend(b"ab");
        let mut rest = vec![1];
        rest.extend("Árvíz".encode_utf16().flat_map(u16::to_le_bytes));
        rest.extend([0; 4]);
        rest.extend(narrow(b"last"));
        let sst = [&[0; 8][..], &narrow(b"first"), &split].concat();
        let name = record(DEFINED_NAME, &[[0; 14].as_slice(), &[0]].concat());
        let globals = [record(SHARED_STRINGS, &sst), record(CONTINUE, &rest), name].concat();
        let sheet = [
            shared(0, 0, 0),
            shared(0, 1, 1),
            shared(0, 2, 2),
            formula(1, 0, &[0x1E, 1, 0, 0x1E, 2, 0, 3]),
            // A cell of the shared formula that follows it.
            formula(1, 1, &[1, 1, 0, 1, 0]),
            record(0x04BC, &[1, 0, 1, 0, 1, 1, 0, 1, 3, 0, 0x1E, 7, 0]),
        ]
        .concat();
        let file = xls(&globals, &[sheet, shared(0, 0, 2)]);
        assert!(matches!(
            bounded(&file, MAX_TEXT_BYTES).unwrap(),
            Cow::Owned(_)
        ));

        let (rows, name, sheets) = read_workbook(&file, None, 100).unwrap();
        assert_eq!(rows, [vec!["first", "abÁrvíz", "last"], vec!["1.5", "1.5"]]);
        assert_eq!((name.as_str(), sheets.len()), ("S1", 2));
        let (rows, ..) = read_workbook(&file, Some("S2"), 100).unwrap();
        assert_eq!(rows, [["last"]]);

        // The counted text is that of the cells: "first", "abÁrvíz" and "last" twice.
        let text = "firstabÁrvízlastlast".len();
        assert!(bounded(&file, text).is_ok());
        assert!(bounded(&file, text - 1).is_err());
    }

    #[test]
    fn a_long_shared_string_in_many_cells_is_refused() {
        let long = [&[0; 8][..], &narrow(&[b'x'; 8000])].concat();
        let cells = |n: u16| (0..n).flat_map(|row| shared(row, 0, 0)).collect::<Vec<_>>();
        let globals = record(SHARED_STRINGS, &long);
        let n = (MAX_TEXT_BYTES / 8000) as u16;
        // Also when the cells are spread over the sheets, or all in one place.
        for sheets in [
            vec![cells(n + 1)],
            vec![cells(n / 2 + 1), cells(n / 2 + 1)],
            vec![shared(0, 0, 0).repeat(usize::from(n) + 1)],
        ] {
            let file = xls(&globals, &sheets);
            assert!(file.len() < 256 * 1024);
            assert!(error(&file).contains("64 MiB of text"));
        }
        assert!(read_workbook(&xls(&globals, &[cells(50)]), None, 100).is_ok());
    }

    #[test]
    fn a_long_shared_formula_is_not_spelled_out() {
        // 1,000 spaces 255 wide: 250 KB of text in each of the cells.
        let mut tokens = vec![0x1E, 1, 0];
        tokens.extend([0x19, 0x40, 0, 255].repeat(1000));
        let mut shared = vec![0, 0, 0xFF, 0xFF, 0, 0, 0, 0];
        shared.extend((tokens.len() as u16).to_le_bytes());
        shared.extend(tokens);
        let mut sheet = record(0x04BC, &shared);
        sheet.extend((0..20_000).flat_map(|row| formula(row, 0, &[1, 0, 0, 0, 0])));
        let file = xls(&[], &[sheet]);
        let (rows, ..) = read_workbook(&file, None, 20_000).unwrap();
        assert_eq!(rows.len(), 20_000);
        assert_eq!(rows[19_999], ["1.5"]);
    }

    #[test]
    fn sheets_that_share_their_records_are_refused() {
        // Six sheets at one place.
        let globals: Vec<u8> = (0..6)
            .flat_map(|n| {
                let mut data = 200u32.to_le_bytes().to_vec();
                data.extend([0, 0, 1, 0, b'A' + n]);
                record(BOUND_SHEET, &data)
            })
            .collect();
        let mut stream = [record(BOF, &le(&[0x0600, 5])), globals, record(EOF, &[])].concat();
        stream.resize(200, 0);
        stream.extend(record(BOF, &le(&[0x0600, 0x10])));
        stream.extend(record(0x00E5, &[0; 10]).repeat(1000));
        stream.extend(record(EOF, &[]));
        assert!(error(&container(&stream)).contains("overlap"));
    }

    #[test]
    fn broken_files_give_errors() {
        let file = xls(&[], &[shared(0, 0, 0)]);
        for len in (0..file.len()).step_by(97) {
            let _ = read_workbook(&file[..len], None, 100);
        }
        assert!(error(&container(b"")).contains("no sheets"));
    }
}
