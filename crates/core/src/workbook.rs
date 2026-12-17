//! Reads one sheet of a spreadsheet into text rows with bounded memory (ADR-0014).
//!
//! A small file can ask for a lot: ZIP parts inflate about 1000:1, and two cells in opposite
//! corners span a whole sheet. `calamine` keeps only part of that in check, so the archive is
//! measured before it is opened, and the cells are collected sparsely where `calamine` streams
//! them (xlsx, xlsb) and counted up front where it does not (ods, xls).

mod xls;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{BufReader, Cursor, Read};

use calamine::{Data, DataRef, Reader as _, Sheets};
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use crate::command::CommandError;

/// Most bytes the parts of a zipped workbook may inflate to, all together.
const MAX_INFLATED_BYTES: u64 = 128 * 1024 * 1024;
/// Most cells held in memory, counting the empty ones between used cells.
const MAX_CELLS: usize = 5_000_000;
/// Most text taken from the cells. A shared or repeated string counts once per cell.
const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;
/// Most format records in the styles part: Excel's 65,490 cell formats, for cells and for styles.
const MAX_FORMATS: usize = 2 * 65_536;
/// Longest tag in the styles part. `calamine` copies font names and number formats per format.
const MAX_STYLE_TAG: usize = 2048;
/// Columns of an .ods sheet; `calamine` ignores the rest.
const ODS_COLUMNS: usize = 16_384;
/// Most spaces `calamine` expands one `text:s` to.
const ODS_SPACES: usize = 32_767;
/// First bytes of an .xls file (an OLE compound file).
const XLS_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

/// Raw rows of one sheet, its name, and every sheet name.
pub(crate) type Workbook = (Vec<Vec<String>>, String, Vec<String>);

fn unreadable(e: impl std::fmt::Display) -> CommandError {
    CommandError::bad_params(format!("not a readable spreadsheet: {e}"))
        .with_param("path")
        .with_hint("use .xlsx, .xls or .ods, or export the sheet as CSV")
}

fn too_large(what: String) -> CommandError {
    CommandError::bad_params(format!("the spreadsheet is too large: {what}"))
        .with_param("path")
        .with_hint("delete unused sheets and stray cells, or export the sheet as CSV")
}

fn too_many_cells() -> CommandError {
    too_large(format!("its used range has more than {MAX_CELLS} cells"))
}

fn too_much_text() -> CommandError {
    too_large(format!(
        "its cells hold more than {} MiB of text",
        MAX_TEXT_BYTES / 1024 / 1024
    ))
}

/// Read one sheet of a workbook (xlsx, xlsm, xlsb, xls, ods) into raw rows. Blank rows are
/// skipped, so they do not count towards `max_rows`; reading stops once that many are found.
pub(crate) fn read_workbook(
    bytes: &[u8],
    sheet: Option<&str>,
    max_rows: usize,
) -> Result<Workbook, CommandError> {
    let mut wb = open(bytes)?;
    let sheets = wb.sheet_names();
    let name = match sheet {
        Some(s) if sheets.iter().any(|n| n == s) => s.to_owned(),
        Some(s) => {
            return Err(CommandError::not_found(format!("no sheet named `{s}`"))
                .with_param("sheet")
                .with_accepted(sheets.clone()));
        }
        None => sheets
            .first()
            .cloned()
            .ok_or_else(|| CommandError::bad_params("the workbook has no sheets"))?,
    };
    let rows = read_sheet(&mut wb, &name, max_rows)?;
    Ok((rows, name, sheets))
}

fn open(bytes: &[u8]) -> Result<Sheets<Cursor<Cow<'_, [u8]>>>, CommandError> {
    if bytes.starts_with(&XLS_MAGIC) {
        let mut options = calamine::XlsOptions::default();
        options.max_cells = MAX_CELLS;
        let file = Cursor::new(xls::bounded(bytes, MAX_TEXT_BYTES)?);
        return match calamine::Xls::new_with_options(file, options) {
            Ok(wb) => Ok(Sheets::Xls(wb)),
            Err(calamine::XlsError::CellLimitExceeded { .. }) => Err(too_many_cells()),
            Err(e) => Err(unreadable(e)),
        };
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(unreadable)?;
    check_inflated_size(&mut zip)?;
    let file = Cursor::new(Cow::Borrowed(bytes));
    if zip.index_for_name("mimetype").is_some() && zip.index_for_name("content.xml").is_some() {
        check_ods_cells(&mut zip)?;
        return calamine::Ods::new(file)
            .map(Sheets::Ods)
            .map_err(unreadable);
    }
    check_styles(&mut zip)?;
    if let Ok(wb) = calamine::Xlsx::new(file.clone()) {
        return Ok(Sheets::Xlsx(wb));
    }
    calamine::Xlsb::new(file)
        .map(Sheets::Xlsb)
        .map_err(|_| unreadable("cannot detect the file format"))
}

/// Inflate every part once, into nothing: the sizes in the ZIP headers can lie. `zip` ends a
/// part that outgrows its header with an error, for `calamine` too.
fn check_inflated_size(zip: &mut Archive<'_>) -> Result<(), CommandError> {
    let mut total = 0;
    let mut buf = vec![0; 64 * 1024];
    for i in 0..zip.len() {
        // A part that cannot be opened cannot be inflated by `calamine` either.
        let Ok(mut part) = zip.by_index(i) else {
            continue;
        };
        while let Ok(n @ 1..) = part.read(&mut buf) {
            total += n as u64;
            if total > MAX_INFLATED_BYTES {
                return Err(too_large(format!(
                    "it unpacks to more than {} MiB",
                    MAX_INFLATED_BYTES / 1024 / 1024
                )));
            }
        }
    }
    Ok(())
}

/// Bound what `calamine` builds from the .xlsx styles part: one full style per format record.
fn check_styles(zip: &mut Archive<'_>) -> Result<(), CommandError> {
    for i in 0..zip.len() {
        let Ok(part) = zip.by_index(i) else {
            continue;
        };
        // Part names match in any case, as in `calamine`.
        if !part
            .name_raw()
            .to_ascii_lowercase()
            .ends_with(b"styles.xml")
        {
            continue;
        }
        let mut xml = quick_xml::Reader::from_reader(BufReader::new(part));
        let mut buf = Vec::new();
        let mut formats = 0;
        loop {
            buf.clear();
            match xml.read_event_into(&mut buf).map_err(unreadable)? {
                Event::Start(e) | Event::Empty(e) => {
                    if e.local_name().as_ref() == "xf" {
                        formats += 1;
                    }
                    if formats > MAX_FORMATS || e.len() > MAX_STYLE_TAG {
                        return Err(too_large("it has too many or too long styles".to_owned()));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
    }
    Ok(())
}

/// The first and the one-past-last index of a range.
type Span = (usize, usize);

/// The cells of one .ods table, as `calamine` lays them out.
#[derive(Default)]
struct OdsTable {
    /// Rows so far, repeats included.
    rows: usize,
    /// First and one-past-last used row.
    used_rows: Option<Span>,
    /// First and one-past-last used column.
    used_columns: Option<Span>,
}

impl OdsTable {
    fn cells(&self) -> usize {
        match (self.used_rows, self.used_columns) {
            (Some((top, bottom)), Some((left, right))) => {
                (bottom - top).saturating_mul(right - left)
            }
            _ => 0,
        }
    }
}

fn union(a: Option<Span>, b: Span) -> Option<Span> {
    Some(a.map_or(b, |a| (a.0.min(b.0), a.1.max(b.1))))
}

fn repeats(e: &BytesStart<'_>, name: &str) -> Result<usize, CommandError> {
    match e.try_get_attribute(name).map_err(unreadable)? {
        Some(a) => a.value.parse().map_err(unreadable),
        None => Ok(1),
    }
}

/// Count the cells and the text of every .ods table. `calamine` expands repeated rows and
/// columns of all tables into dense ranges as it opens the file.
fn check_ods_cells(zip: &mut Archive<'_>) -> Result<(), CommandError> {
    let part = zip.by_name("content.xml").map_err(unreadable)?;
    let mut xml = quick_xml::Reader::from_reader(BufReader::new(part));
    xml.config_mut().expand_empty_elements = true;
    let mut buf = Vec::new();

    let (mut cells, mut text) = (0usize, 0usize);
    let mut table = OdsTable::default();
    // The open row: its repeats, the columns so far, the used columns and the text.
    let mut row: Option<(usize, usize, Option<Span>, usize)> = None;
    // The open cell: its repeats, whether it has a value, and its text.
    let mut cell: Option<(usize, bool, usize)> = None;
    loop {
        buf.clear();
        match xml.read_event_into(&mut buf).map_err(unreadable)? {
            Event::Start(e) => match e.name().as_ref() {
                "table:table-row" => {
                    if row.is_some() {
                        return Err(unreadable("a table row inside another"));
                    }
                    row = Some((repeats(&e, "table:number-rows-repeated")?, 0, None, 0));
                }
                "table:table-cell" | "table:covered-table-cell" if row.is_some() => {
                    if cell.is_some() {
                        return Err(unreadable("a table cell inside another"));
                    }
                    let (mut used, mut len) = (false, 0);
                    for a in e.attributes() {
                        let a = a.map_err(unreadable)?;
                        let key = a.key.as_ref();
                        if key.starts_with("office:")
                            || key == "calcext:value-type"
                            || key == "table:formula"
                        {
                            used = true;
                            len += a.value.len();
                        }
                    }
                    cell = Some((repeats(&e, "table:number-columns-repeated")?, used, len));
                }
                name => {
                    if let Some((_, _, len)) = &mut cell {
                        let n = match name {
                            "text:s" => repeats(&e, "text:c")?.min(ODS_SPACES),
                            _ => 1,
                        };
                        *len = len.saturating_add(n);
                    }
                }
            },
            Event::Text(t) => {
                if let Some((_, _, len)) = &mut cell {
                    *len = len.saturating_add(t.len());
                }
            }
            Event::GeneralRef(r) => {
                if let Some((_, _, len)) = &mut cell {
                    *len = len.saturating_add(r.len());
                }
            }
            Event::End(e) => match e.name().as_ref() {
                "table:table-cell" | "table:covered-table-cell" => {
                    if let (Some((_, columns, used_columns, row_text)), Some((n, used, len))) =
                        (&mut row, cell.take())
                    {
                        let left = *columns;
                        *columns = left.saturating_add(n).min(ODS_COLUMNS);
                        if used && *columns > left {
                            *used_columns = union(*used_columns, (left, *columns));
                            *row_text =
                                row_text.saturating_add(len.saturating_mul(*columns - left));
                        }
                    }
                }
                "table:table-row" => {
                    let Some((n, _, used_columns, row_text)) = row.take() else {
                        continue;
                    };
                    let top = table.rows;
                    table.rows = top.saturating_add(n);
                    if let Some(used) = used_columns {
                        table.used_rows = union(table.used_rows, (top, table.rows));
                        table.used_columns = union(table.used_columns, used);
                        // The row as it is read, before it is repeated.
                        cells = cells.saturating_add(used.1);
                        text = text.saturating_add(row_text.saturating_mul(n.max(1)));
                    }
                    if cells.saturating_add(table.cells()) > MAX_CELLS {
                        return Err(too_many_cells());
                    }
                    if text > MAX_TEXT_BYTES {
                        return Err(too_much_text());
                    }
                }
                "table:table" if row.is_none() => {
                    cells = cells.saturating_add(table.cells());
                    table = OdsTable::default();
                }
                _ => {}
            },
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

fn read_sheet(
    wb: &mut Sheets<Cursor<Cow<'_, [u8]>>>,
    name: &str,
    max_rows: usize,
) -> Result<Vec<Vec<String>>, CommandError> {
    fn failed<E: std::fmt::Display>(name: &str) -> impl Fn(E) -> CommandError {
        move |e| {
            CommandError::bad_params(format!("cannot read sheet `{name}`: {e}")).with_param("sheet")
        }
    }
    let mut grid = Grid::new(max_rows);
    match wb {
        Sheets::Xlsx(wb) => {
            let mut cells = match wb.worksheet_cells_reader(name) {
                // A chart sheet has no cells.
                Err(calamine::XlsxError::NotAWorksheet(_)) => return Ok(Vec::new()),
                cells => cells.map_err(failed(name))?,
            };
            while let Some(c) = cells.next_cell().map_err(failed(name))? {
                if !grid.push(c.get_position(), ref_text(c.get_value()))? {
                    break;
                }
            }
        }
        Sheets::Xlsb(wb) => {
            let mut cells = wb.worksheet_cells_reader(name).map_err(failed(name))?;
            while let Some(c) = cells.next_cell().map_err(failed(name))? {
                if !grid.push(c.get_position(), ref_text(c.get_value()))? {
                    break;
                }
            }
        }
        Sheets::Xls(_) | Sheets::Ods(_) => {
            let range = wb.worksheet_range(name).map_err(failed(name))?;
            for (row, column, value) in range.used_cells() {
                // The range is within `MAX_CELLS`.
                if !grid.push((row as u32, column as u32), Some(cell_text(value)))? {
                    break;
                }
            }
        }
    }
    grid.into_rows()
}

/// The used cells of a sheet, by row.
struct Grid {
    rows: BTreeMap<u32, GridRow>,
    /// First and last column with a cell, over the whole sheet.
    columns: Option<(u32, u32)>,
    cells: usize,
    text: usize,
    /// Rows that are not blank, and how many to read.
    records: usize,
    max_rows: usize,
}

#[derive(Default)]
struct GridRow {
    cells: Vec<(u32, String)>,
    has_text: bool,
}

impl Grid {
    fn new(max_rows: usize) -> Self {
        Self {
            rows: BTreeMap::new(),
            columns: None,
            cells: 0,
            text: 0,
            records: 0,
            max_rows,
        }
    }

    /// Add a cell; `None` is an empty one. Returns whether to go on reading.
    fn push(
        &mut self,
        (row, column): (u32, u32),
        text: Option<String>,
    ) -> Result<bool, CommandError> {
        let Some(text) = text else {
            return Ok(true);
        };
        self.columns = Some(match self.columns {
            Some((first, last)) => (first.min(column), last.max(column)),
            None => (column, column),
        });
        if text.is_empty() {
            return Ok(true);
        }
        self.cells += 1;
        self.text += text.len();
        if self.cells > MAX_CELLS {
            return Err(too_many_cells());
        }
        if self.text > MAX_TEXT_BYTES {
            return Err(too_much_text());
        }
        let row = self.rows.entry(row).or_default();
        if !row.has_text && !text.trim().is_empty() {
            row.has_text = true;
            self.records += 1;
        }
        row.cells.push((column, text));
        Ok(self.records < self.max_rows)
    }

    /// The rows that are not blank, from the first used column. Each ends at its last cell,
    /// except the first, which has the full width of the sheet.
    fn into_rows(self) -> Result<Vec<Vec<String>>, CommandError> {
        let Some((first, last)) = self.columns else {
            return Ok(Vec::new());
        };
        let mut rows = Vec::new();
        let mut total = 0usize;
        for row in self.rows.into_values().filter(|r| r.has_text) {
            let end = if rows.is_empty() {
                last
            } else {
                row.cells.iter().map(|c| c.0).max().unwrap_or(first)
            };
            let width = (end - first) as usize + 1;
            total = total.saturating_add(width);
            if total > MAX_CELLS {
                return Err(too_many_cells());
            }
            let mut out = vec![String::new(); width];
            for (column, text) in row.cells {
                if let Some(cell) = out.get_mut((column - first) as usize) {
                    *cell = text;
                }
            }
            rows.push(out);
        }
        Ok(rows)
    }
}

fn ref_text(c: &DataRef<'_>) -> Option<String> {
    match c {
        DataRef::Empty => None,
        DataRef::SharedString(s) => Some((*s).to_owned()),
        other => Some(cell_text(&other.clone().into())),
    }
}

/// Spreadsheet cell as display text. Whole floats print without a fraction; dates as ISO.
fn cell_text(c: &Data) -> String {
    match c {
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::DateTime(d) if d.is_datetime() => {
            let (y, mo, da, h, mi, s, _) = d.to_ymd_hms_milli();
            if (h, mi, s) == (0, 0, 0) {
                format!("{y:04}-{mo:02}-{da:02}")
            } else if s == 0 {
                format!("{y:04}-{mo:02}-{da:02} {h:02}:{mi:02}")
            } else {
                format!("{y:04}-{mo:02}-{da:02} {h:02}:{mi:02}:{s:02}")
            }
        }
        other => other.to_string(),
    }
}
