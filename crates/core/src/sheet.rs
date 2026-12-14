//! Sheet layout of `export.pdf {sheet}`: labels multi-up on a page (ADR-0052).
//!
//! A sheet is a grid of `rows` × `columns` cells on a page. A cell has the size of the label,
//! so a label is placed at its true size and never scaled. Cells are filled row by row, from
//! the top left; `start` skips the used cells of the first sheet.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::command::CommandError;

/// A4 in mm.
pub const A4_MM: (f64, f64) = (210.0, 297.0);
/// US Letter (8.5 × 11 in) in mm.
pub const LETTER_MM: (f64, f64) = (215.9, 279.4);
/// Smallest and largest side of a custom page, in mm.
pub const PAGE_MM: (f64, f64) = (10.0, 2000.0);
/// Most rows or columns of a sheet.
pub const MAX_CELLS_PER_SIDE: u32 = 100;
/// Slack of the fit check, in mm: sizes come from decimal mm and inch values.
const EPS_MM: f64 = 0.01;

/// Page size of a sheet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SheetPage {
    /// 210 × 297 mm.
    #[default]
    A4,
    /// 215.9 × 279.4 mm (8.5 × 11 in).
    Letter,
    /// `page_width_mm` × `page_height_mm`.
    Custom,
}

/// The `sheet` parameter of `export.pdf`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetParams {
    /// Page size: `a4` (default, 210 × 297 mm), `letter` (215.9 × 279.4 mm) or `custom`.
    #[serde(default)]
    pub page: SheetPage,
    /// Page width in mm, 10–2000; for `custom` only, where it is required.
    #[serde(default)]
    pub page_width_mm: Option<f64>,
    /// Page height in mm, 10–2000; for `custom` only, where it is required.
    #[serde(default)]
    pub page_height_mm: Option<f64>,
    /// Label rows per sheet, 1–100. Default: as many as fit.
    #[serde(default)]
    pub rows: Option<u32>,
    /// Label columns per sheet, 1–100. Default: as many as fit.
    #[serde(default)]
    pub columns: Option<u32>,
    /// Page top to the first row, in mm. Default: the grid is centred vertically.
    #[serde(default)]
    pub margin_top_mm: Option<f64>,
    /// Page left to the first column, in mm. Default: the grid is centred horizontally.
    #[serde(default)]
    pub margin_left_mm: Option<f64>,
    /// Space between two columns in mm (default 0).
    #[serde(default)]
    pub gap_x_mm: f64,
    /// Space between two rows in mm (default 0).
    #[serde(default)]
    pub gap_y_mm: f64,
    /// First cell to fill on the first sheet, 1-based, counted row by row from the top left
    /// (default 1). Later sheets start at their first cell.
    #[serde(default)]
    pub start: Option<u32>,
}

/// A sheet with every default filled in: the `sheet` of the `export.pdf` result.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SheetLayout {
    pub page_width_mm: f64,
    pub page_height_mm: f64,
    pub rows: u32,
    pub columns: u32,
    pub margin_top_mm: f64,
    pub margin_left_mm: f64,
    pub gap_x_mm: f64,
    pub gap_y_mm: f64,
    /// First cell filled on the first sheet, 1-based.
    pub start: u32,
    /// Cell width: the label's width in mm.
    pub cell_width_mm: f64,
    /// Cell height: the label's height in mm.
    pub cell_height_mm: f64,
}

/// Where a label goes: the sheet and the top left corner of its cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// 0-based sheet.
    pub sheet: usize,
    /// Page left to the cell's left edge, in mm.
    pub x_mm: f64,
    /// Page top to the cell's top edge, in mm.
    pub y_mm: f64,
}

fn bad(param: &str, message: String) -> CommandError {
    CommandError::bad_params(message).with_param(format!("sheet.{param}"))
}

/// A length that must be a number of at least 0.
fn length(param: &str, v: f64) -> Result<f64, CommandError> {
    if v.is_finite() && v >= 0.0 {
        Ok(v)
    } else {
        Err(bad(param, format!("{param} must be 0 or more")))
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// One axis of the grid: the cell count (as many as fit when not given) and the margin (the
/// grid centred when not given). `Err` names the parameter and says how much is missing.
fn axis(
    page: f64,
    cell: f64,
    gap: f64,
    count: Option<u32>,
    margin: Option<f64>,
    names: (&str, &str, &str),
) -> Result<(u32, f64), CommandError> {
    let (count_name, margin_name, side) = names;
    let n = match count {
        Some(n) if (1..=MAX_CELLS_PER_SIDE).contains(&n) => n,
        Some(_) => {
            return Err(bad(
                count_name,
                format!("{count_name} must be 1–{MAX_CELLS_PER_SIDE}"),
            ));
        }
        None => {
            // The given margin is kept on both sides.
            let usable = page - 2.0 * margin.unwrap_or(0.0);
            let fit = ((usable + gap + EPS_MM) / (cell + gap)).floor();
            if fit < 1.0 {
                return Err(bad(
                    count_name,
                    format!(
                        "the label is {cell} mm {side} and does not fit the page ({page} mm \
                         with the margins)"
                    ),
                )
                .with_hint("use a larger page, smaller margins or a smaller label"));
            }
            (fit as u32).min(MAX_CELLS_PER_SIDE)
        }
    };
    let grid = f64::from(n) * cell + f64::from(n - 1) * gap;
    let margin = margin.unwrap_or_else(|| ((page - grid) / 2.0).max(0.0));
    let over = margin + grid - page;
    if over > EPS_MM {
        return Err(bad(
            count_name,
            format!(
                "{n} {count_name} of {cell} mm with {gap} mm gaps and a {} mm {margin_name} \
                 need {} mm; the page is {page} mm {side}",
                round3(margin),
                round3(margin + grid),
            ),
        )
        .with_hint(format!(
            "use fewer {count_name}, a smaller margin or gap, or a larger page"
        )));
    }
    Ok((n, round3(margin)))
}

impl SheetParams {
    /// The page size in mm.
    fn page_mm(&self) -> Result<(f64, f64), CommandError> {
        let side = |name: &str, v: Option<f64>| match (self.page, v) {
            (SheetPage::Custom, Some(v))
                if v.is_finite() && (PAGE_MM.0..=PAGE_MM.1).contains(&v) =>
            {
                Ok(v)
            }
            (SheetPage::Custom, Some(_)) => Err(bad(
                name,
                format!("{name} must be {}–{} mm", PAGE_MM.0, PAGE_MM.1),
            )),
            (SheetPage::Custom, None) => Err(bad(name, format!("a custom page needs {name}"))),
            (_, Some(_)) => Err(bad(
                name,
                format!("{name} is for `page: custom`; a4 and letter have a fixed size"),
            )),
            (_, None) => Ok(0.0),
        };
        let w = side("page_width_mm", self.page_width_mm)?;
        let h = side("page_height_mm", self.page_height_mm)?;
        Ok(match self.page {
            SheetPage::A4 => A4_MM,
            SheetPage::Letter => LETTER_MM,
            SheetPage::Custom => (w, h),
        })
    }

    /// Check the sheet for a `label_width_mm` × `label_height_mm` label and fill in the
    /// defaults. A grid that does not fit the page is an error, never clipped.
    pub fn layout(
        &self,
        label_width_mm: f64,
        label_height_mm: f64,
    ) -> Result<SheetLayout, CommandError> {
        let (page_w, page_h) = self.page_mm()?;
        let gap_x = length("gap_x_mm", self.gap_x_mm)?;
        let gap_y = length("gap_y_mm", self.gap_y_mm)?;
        let left = self
            .margin_left_mm
            .map(|v| length("margin_left_mm", v))
            .transpose()?;
        let top = self
            .margin_top_mm
            .map(|v| length("margin_top_mm", v))
            .transpose()?;
        let (columns, margin_left_mm) = axis(
            page_w,
            label_width_mm,
            gap_x,
            self.columns,
            left,
            ("columns", "left margin", "wide"),
        )?;
        let (rows, margin_top_mm) = axis(
            page_h,
            label_height_mm,
            gap_y,
            self.rows,
            top,
            ("rows", "top margin", "high"),
        )?;
        let start = self.start.unwrap_or(1);
        if !(1..=rows * columns).contains(&start) {
            return Err(bad(
                "start",
                format!(
                    "start must be 1–{}: the sheet has {rows} rows of {columns}",
                    rows * columns
                ),
            ));
        }
        Ok(SheetLayout {
            page_width_mm: page_w,
            page_height_mm: page_h,
            rows,
            columns,
            margin_top_mm,
            margin_left_mm,
            gap_x_mm: gap_x,
            gap_y_mm: gap_y,
            start,
            cell_width_mm: label_width_mm,
            cell_height_mm: label_height_mm,
        })
    }
}

impl SheetLayout {
    /// Cells of one sheet.
    pub fn per_sheet(&self) -> usize {
        self.rows as usize * self.columns as usize
    }

    /// The cell of label `index` (0-based) of the job: row by row, after the cells `start`
    /// skips on the first sheet.
    pub fn cell(&self, index: usize) -> Cell {
        let slot = index + self.start.saturating_sub(1) as usize;
        let per = self.per_sheet().max(1);
        let columns = (self.columns as usize).max(1);
        let (row, column) = ((slot % per) / columns, (slot % per) % columns);
        Cell {
            sheet: slot / per,
            x_mm: self.margin_left_mm + column as f64 * (self.cell_width_mm + self.gap_x_mm),
            y_mm: self.margin_top_mm + row as f64 * (self.cell_height_mm + self.gap_y_mm),
        }
    }

    /// Sheets that `labels` labels need.
    pub fn sheets(&self, labels: usize) -> usize {
        (labels + self.start.saturating_sub(1) as usize).div_ceil(self.per_sheet().max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(json: serde_json::Value) -> SheetParams {
        serde_json::from_value(json).unwrap_or_default()
    }

    #[test]
    fn defaults_fill_and_centre_the_page() {
        let l = sheet(serde_json::json!({})).layout(63.5, 38.1).ok();
        let l = l.as_ref();
        assert_eq!(l.map(|l| (l.columns, l.rows)), Some((3, 7)));
        assert_eq!(l.map(|l| l.margin_left_mm), Some(9.75));
        assert_eq!(l.map(|l| l.margin_top_mm), Some(15.15));
        assert_eq!(l.map(SheetLayout::per_sheet), Some(21));
    }

    #[test]
    fn cells_run_row_by_row_and_start_counts_once() {
        let p = sheet(serde_json::json!({
            "rows": 2, "columns": 3, "margin_left_mm": 5, "margin_top_mm": 10,
            "gap_x_mm": 2, "gap_y_mm": 1, "start": 3,
        }));
        let Ok(l) = p.layout(40.0, 30.0) else {
            unreachable!("the grid fits")
        };
        let at = |i| {
            let c = l.cell(i);
            (c.sheet, c.x_mm, c.y_mm)
        };
        assert_eq!(at(0), (0, 89.0, 10.0));
        assert_eq!(at(1), (0, 5.0, 41.0));
        assert_eq!(at(3), (0, 89.0, 41.0));
        assert_eq!(at(4), (1, 5.0, 10.0));
        assert_eq!((l.sheets(4), l.sheets(5), l.sheets(10)), (1, 2, 2));
    }

    #[test]
    fn a_grid_larger_than_the_page_is_refused() {
        let param = |json| {
            sheet(json)
                .layout(40.0, 30.0)
                .err()
                .and_then(|e| e.param)
                .unwrap_or_default()
        };
        assert_eq!(param(serde_json::json!({"columns": 6})), "sheet.columns");
        assert_eq!(param(serde_json::json!({"rows": 10})), "sheet.rows");
        assert_eq!(
            param(serde_json::json!({"columns": 5, "margin_left_mm": 11})),
            "sheet.columns"
        );
        assert_eq!(param(serde_json::json!({"start": 0})), "sheet.start");
        assert_eq!(param(serde_json::json!({"gap_x_mm": -1})), "sheet.gap_x_mm");
        assert_eq!(
            param(serde_json::json!({"page": "custom", "page_width_mm": 100})),
            "sheet.page_height_mm"
        );
        assert_eq!(
            param(serde_json::json!({"page_width_mm": 100})),
            "sheet.page_width_mm"
        );
        // 5 × 40 mm and 4 × 2.5 mm gaps are exactly 210 mm.
        assert!(
            sheet(serde_json::json!({"columns": 5, "gap_x_mm": 2.5, "margin_left_mm": 0}))
                .layout(40.0, 30.0)
                .is_ok()
        );
    }
}
