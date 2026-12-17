//! `export.png`, `export.pdf`: write the print raster to a file (ADR-0018).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::data::record_index;
use super::device::MAX_JOB_LABELS;
use super::render::{pick_dpi, render_error};
use super::render_options_for;
use crate::command::{Command, CommandError, CommandMeta, Ctx};
use crate::services::RenderOptions;
use crate::sheet::{SheetLayout, SheetParams};

fn write_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), CommandError> {
    std::fs::write(path, bytes).map_err(|e| {
        CommandError::internal(format!("cannot write {}: {e}", path.display()))
            .with_param("path")
            .with_hint("check the directory exists and is writable")
    })
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PngParams {
    #[serde(default)]
    pub doc_id: Option<String>,
    /// Target `.png` file.
    pub path: String,
    /// Resolution in dpi; defaults to the label's printer model dpi, else 203.
    #[serde(default)]
    pub dpi: Option<u32>,
    /// 0-based page index (default 0).
    #[serde(default)]
    pub page: Option<usize>,
    /// Data record, 1-based (default 1).
    #[serde(default)]
    pub record: Option<usize>,
    /// Variable values for this job only, by name. They replace the document's values in
    /// the bindings and leave the document as it is; meant for the variables marked
    /// `ask_at_print` (see `variable.set`).
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PngOutput {
    pub path: String,
    pub bytes: usize,
    pub width_dots: u32,
    pub height_dots: u32,
    pub dpi: u32,
}

/// `export.png`
#[derive(Debug)]
pub struct ExportPng;

impl Command for ExportPng {
    const ID: &'static str = "export.png";
    type Params = PngParams;
    type Output = PngOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Export PNG",
            "Write one label as a 1-bit PNG: the exact print raster at `dpi` (default: the \
             model's, else 203), for `page` and data `record` (1-based, default 1). \
             `variables` gives variable values for this export only. A label with \
             fit_length (doc.set_label) is exported at its fitted length.",
        )
        .undoable(false)
        .journal(false)
        .side_effects()
    }

    fn run(ctx: &mut Ctx<'_>, p: PngParams) -> Result<PngOutput, CommandError> {
        let doc = ctx.doc_arc(p.doc_id.as_deref())?;
        let path = ctx.check_path("path", &p.path, true)?;
        let doc = super::job_doc(ctx, doc, p.variables)?;
        let dpi = pick_dpi(ctx, &doc, p.dpi)?;
        let record = p.record.unwrap_or(1);
        let row = record_index(&doc, record)?;
        let opts = render_options_for(&doc, dpi, p.page.unwrap_or(0), row, record as u64 - 1);
        let renderer = ctx.services().renderer.clone();
        let out = crate::fit::render(&*renderer, &doc, &opts).map_err(render_error)?;
        let png = renderer.to_png(&out.bitmap).map_err(render_error)?;
        write_file(&path, &png)?;
        Ok(PngOutput {
            path: p.path,
            bytes: png.len(),
            width_dots: out.bitmap.width(),
            height_dots: out.bitmap.height(),
            dpi,
        })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PdfParams {
    #[serde(default)]
    pub doc_id: Option<String>,
    /// Target `.pdf` file.
    pub path: String,
    /// Raster resolution in dpi; defaults to the label's printer model dpi, else 203.
    #[serde(default)]
    pub dpi: Option<u32>,
    /// Data records, 1-based: `all` (default), `3`, `1,4,6-9`. Needs a data source.
    #[serde(default)]
    pub records: Option<String>,
    /// Labels without a data source, 1–5000 (default 1); serials advance per label.
    #[serde(default)]
    pub count: Option<u32>,
    /// Variable values for this job only, by name. They replace the document's values in
    /// the bindings and leave the document as it is; meant for the variables marked
    /// `ask_at_print` (see `variable.set`).
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    /// Lay the labels out multi-up on sheets (A4, Letter or a custom page) instead of one
    /// page per label: a grid of `rows` × `columns` cells of the label's size, filled row by
    /// row. A grid that does not fit the page is refused.
    #[serde(default)]
    pub sheet: Option<SheetParams>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PdfOutput {
    pub path: String,
    pub bytes: usize,
    /// PDF pages written: labels × document pages, or with `sheet` the sheets.
    pub pages: usize,
    /// Label rasters in the file: labels × document pages.
    pub labels: usize,
    pub dpi: u32,
    /// With `sheet`: the layout used, every default filled in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<SheetLayout>,
}

/// `export.pdf`
#[derive(Debug)]
pub struct ExportPdf;

impl Command for ExportPdf {
    const ID: &'static str = "export.pdf";
    type Params = PdfParams;
    type Output = PdfOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Export PDF",
            "Write labels to a PDF, one page per label sized to the label in mm, each the exact \
             1-bit print raster at `dpi`. With data: one label per record (`records` like \
             `1,3,5-7`, default all); without: `count` labels (default 1) with serials \
             advancing. `variables` gives variable values for this export only. With \
             fit_length (doc.set_label) every page is as long as its own label. `sheet` puts \
             the labels multi-up on A4, Letter or custom pages for an office printer: \
             {page, rows, columns, margin_top_mm, margin_left_mm, gap_x_mm, gap_y_mm, start}; \
             a cell is the label's size (no scaling), cells fill row by row, `start` \
             (1-based) skips used cells of the first sheet, rows and columns default to as \
             many as fit and absent margins centre the grid. A grid larger than the page is \
             bad_params. On a sheet a fit_length label has its design length.",
        )
        .undoable(false)
        .journal(false)
        .side_effects()
    }

    fn run(ctx: &mut Ctx<'_>, p: PdfParams) -> Result<PdfOutput, CommandError> {
        let doc = ctx.doc_arc(p.doc_id.as_deref())?;
        let path = ctx.check_path("path", &p.path, true)?;
        let doc = super::job_doc(ctx, doc, p.variables)?;
        let dpi = pick_dpi(ctx, &doc, p.dpi)?;
        let labels: Vec<Option<usize>> = match &doc.data {
            Some(data) => {
                if p.count.is_some() {
                    return Err(CommandError::bad_params(
                        "`count` is for documents without data; use `records`",
                    )
                    .with_param("count"));
                }
                super::parse_records(p.records.as_deref().unwrap_or("all"), data.rows.len())
                    .map_err(|e| CommandError::bad_params(e).with_param("records"))?
                    .into_iter()
                    .map(Some)
                    .collect()
            }
            None => {
                if p.records.is_some() {
                    return Err(CommandError::bad_params("`records` needs a data source")
                        .with_param("records"));
                }
                let n = p.count.unwrap_or(1);
                if !(1..=MAX_JOB_LABELS as u32).contains(&n) {
                    return Err(CommandError::bad_params(format!(
                        "count must be 1–{MAX_JOB_LABELS}"
                    ))
                    .with_param("count"));
                }
                vec![None; n as usize]
            }
        };
        if labels.is_empty() {
            return Err(CommandError::bad_params("no records to export").with_param("records"));
        }
        let total = labels.len() * doc.pages.len();
        if total > MAX_JOB_LABELS {
            return Err(CommandError::bad_params(format!(
                "{total} pages; at most {MAX_JOB_LABELS} are exported at once"
            ))
            .with_param("records"));
        }
        // Checked before anything is rendered: a sheet that cannot hold the label is refused.
        let layout = p
            .sheet
            .as_ref()
            .map(|s| s.layout(doc.label.width_mm, doc.label.height_mm))
            .transpose()?;
        let renderer = ctx.services().renderer.clone();
        // One time for every label, as in a print job.
        let now = crate::datetime::clock(&doc);
        let mut pages = Vec::with_capacity(total);
        // A label fitted to its content has its own length; the others the document's.
        let mut lengths = Vec::with_capacity(total);
        for (n, row) in labels.into_iter().enumerate() {
            for page in 0..doc.pages.len() {
                let opts = RenderOptions {
                    dpi,
                    page,
                    values: super::binding_values_at(&doc, row, n as u64, 0, Some(now)),
                };
                if layout.is_some() {
                    // The cells of a sheet have one size: the design length, never a fitted one.
                    pages.push(renderer.render(&doc, &opts).map_err(render_error)?.bitmap);
                    continue;
                }
                let label = crate::fit::render_label(&*renderer, &doc, &opts, false, 0)
                    .map_err(render_error)?;
                lengths.push(label.fit.map_or(doc.label.height_mm, |f| f.length_mm));
                pages.push(label.out.bitmap);
            }
        }
        let (pdf, written) = match &layout {
            Some(l) => {
                if doc.label.active_fit().is_some() {
                    ctx.warn(format!(
                        "fit_length is not used on a sheet: every label has the design length \
                         of {} mm",
                        doc.label.height_mm
                    ));
                }
                let mut sheets = vec![Vec::new(); l.sheets(pages.len())];
                for (i, bitmap) in pages.iter().enumerate() {
                    let cell = l.cell(i);
                    if let Some(sheet) = sheets.get_mut(cell.sheet) {
                        sheet.push(crate::pdf::Placed {
                            bitmap,
                            x_mm: cell.x_mm,
                            y_mm: cell.y_mm,
                            width_mm: l.cell_width_mm,
                            height_mm: l.cell_height_mm,
                        });
                    }
                }
                let pdf = crate::pdf::write_pdf_sheets(
                    &sheets,
                    l.page_width_mm,
                    l.page_height_mm,
                    &doc.name,
                );
                (pdf, sheets.len())
            }
            None => {
                let pdf = crate::pdf::write_pdf_lengths(
                    &pages,
                    doc.label.width_mm,
                    |i| lengths.get(i).copied().unwrap_or(doc.label.height_mm),
                    &doc.name,
                );
                (pdf, pages.len())
            }
        };
        write_file(&path, &pdf)?;
        Ok(PdfOutput {
            path: p.path,
            bytes: pdf.len(),
            pages: written,
            labels: pages.len(),
            dpi,
            sheet: layout,
        })
    }
}
