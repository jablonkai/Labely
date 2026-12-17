//! The export dialog (design screen 12) and the export it starts.

use egui::{Color32, RichText, Ui, vec2};
use labely_i18n::Arg;
use serde_json::json;

use crate::app::{Dialog, LabelyApp};
use crate::dialogs::dialog_header;
use crate::work::{self, Kind};
use crate::{icons, theme, widgets};

/// Export dialog state.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportForm {
    pub pdf: bool,
    pub dpi: u32,
    /// Every record instead of the current one.
    pub all: bool,
    /// Target file; `{record}` is replaced by the record number for PNG.
    pub path: String,
    /// PDF: the labels multi-up on sheets.
    pub sheet: SheetForm,
    /// The export this dialog started, in `LabelyApp::work`.
    pub job: Option<u64>,
}

/// The sheet options of the export dialog: the `sheet` of `export.pdf` (ADR-0052). They last
/// as long as the dialog; nothing of them is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetForm {
    pub on: bool,
    /// 0 A4, 1 US Letter, 2 custom.
    pub page: usize,
    pub page_width_mm: f64,
    pub page_height_mm: f64,
    /// 0: as many as fit.
    pub rows: u32,
    /// 0: as many as fit.
    pub columns: u32,
    /// The grid centred on the page instead of the two margins.
    pub centred: bool,
    pub margin_top_mm: f64,
    pub margin_left_mm: f64,
    pub gap_x_mm: f64,
    pub gap_y_mm: f64,
    /// First cell filled on the first sheet, 1-based.
    pub start: u32,
}

impl Default for SheetForm {
    fn default() -> Self {
        Self {
            on: false,
            page: 0,
            page_width_mm: 210.0,
            page_height_mm: 297.0,
            rows: 0,
            columns: 0,
            centred: true,
            margin_top_mm: 10.0,
            margin_left_mm: 10.0,
            gap_x_mm: 0.0,
            gap_y_mm: 0.0,
            start: 1,
        }
    }
}

impl SheetForm {
    /// The `sheet` parameter; `None` while the switch is off.
    pub fn params(&self) -> Option<serde_json::Value> {
        if !self.on {
            return None;
        }
        let page = match self.page {
            0 => "a4",
            1 => "letter",
            _ => "custom",
        };
        let mut p = json!({
            "page": page,
            "gap_x_mm": self.gap_x_mm,
            "gap_y_mm": self.gap_y_mm,
            "start": self.start,
        });
        if self.page >= 2 {
            p["page_width_mm"] = json!(self.page_width_mm);
            p["page_height_mm"] = json!(self.page_height_mm);
        }
        if self.rows > 0 {
            p["rows"] = json!(self.rows);
        }
        if self.columns > 0 {
            p["columns"] = json!(self.columns);
        }
        if !self.centred {
            p["margin_top_mm"] = json!(self.margin_top_mm);
            p["margin_left_mm"] = json!(self.margin_left_mm);
        }
        Some(p)
    }
}

impl ExportForm {
    pub fn new(app: &LabelyApp, pdf: bool) -> Self {
        let path = app
            .session
            .doc_path(None)
            .map(|p| {
                let mut p = p.to_path_buf();
                p.set_extension(if pdf { "pdf" } else { "png" });
                p.display().to_string()
            })
            .unwrap_or_default();
        Self {
            pdf,
            dpi: 300,
            all: false,
            path,
            sheet: SheetForm::default(),
            job: None,
        }
    }

    /// Path with the right extension; for several PNG files, `{record}` (or a `-001` suffix)
    /// numbers them.
    fn target(&self, record: Option<usize>) -> String {
        let ext = if self.pdf { "pdf" } else { "png" };
        let mut p = std::path::PathBuf::from(self.path.trim());
        if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case(ext)) {
            p.set_extension(ext);
        }
        let s = p.display().to_string();
        match record {
            None => s.replace("{record}", ""),
            Some(r) if s.contains("{record}") => s.replace("{record}", &format!("{r:03}")),
            Some(r) => {
                let stem = p
                    .file_stem()
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_default();
                p.with_file_name(format!("{stem}-{r:03}.{ext}"))
                    .display()
                    .to_string()
            }
        }
    }
}

/// Export to PNG or PDF (design screen 12). The files are written off the UI thread, from
/// the label as it was when Export was pressed. The dialog stays open until that is done, so
/// a failure leaves the form; closed meanwhile, the export goes on and the status line tells
/// how it ended.
pub(crate) fn export(app: &mut LabelyApp, ui: &mut Ui, f: &mut ExportForm) -> bool {
    ui.set_width(500.0);
    let running = app.work.running(Kind::Export);
    let mine = running && f.job.is_some();
    let title = app.i18n.t("export-title");
    let mut close = dialog_header(app, ui, &title);
    let records = app
        .session
        .doc(None)
        .and_then(|d| d.data.as_ref().map(|d| d.rows.len()))
        .unwrap_or(0);
    ui.add_enabled_ui(!mine, |ui| export_fields(app, ui, f, records));
    ui.add_space(10.0);
    ui.separator();
    ui.horizontal(|ui| {
        // Share as a link or a QR code instead of a file (ADR-0057).
        for (icon, key, qr) in [("link", "share-link", false), ("qr", "share-qr", true)] {
            if icons::text_button(ui, icon, &app.i18n.t(key), None, theme::pal().text, None)
                .clicked()
                && let Some(d) = crate::share::open_share(app, qr)
            {
                app.ui.dialog_next.push_front(d);
                close = true;
            }
        }
        theme::trailing(ui, |ui| {
            let go = ui
                .add_enabled_ui(!running, |ui| {
                    icons::text_button(
                        ui,
                        "download",
                        &app.i18n.t("export-action"),
                        Some(theme::pal().primary),
                        Color32::WHITE,
                        None,
                    )
                })
                .inner;
            if go.clicked() {
                if f.path.trim().is_empty() {
                    browse_export(app, f);
                }
                if !f.path.trim().is_empty() {
                    start_export(app, f, records);
                }
            }
            let cancel = if mine {
                "action-close"
            } else {
                "action-cancel"
            };
            if ui
                .add(egui::Button::new(app.i18n.t(cancel)).min_size(vec2(0.0, 32.0)))
                .clicked()
            {
                close = true;
            }
            if running {
                ui.add(egui::Spinner::new().size(14.0));
            }
        });
    });
    close
}

/// What to export and where to.
fn export_fields(app: &mut LabelyApp, ui: &mut Ui, f: &mut ExportForm, records: usize) {
    let bold = |t: String| RichText::new(t).font(theme::bold(12.5));
    let full = |ui: &mut Ui, items: &[(String, Option<&str>)], sel: usize| {
        ui.scope(|ui| {
            ui.set_width(ui.available_width());
            widgets::segmented(ui, items, sel)
        })
        .inner
    };
    ui.label(bold(app.i18n.t("export-format")));
    if let Some(i) = full(
        ui,
        &[("PNG".into(), None), ("PDF".into(), None)],
        usize::from(f.pdf),
    ) {
        f.pdf = i == 1;
    }
    ui.add_space(8.0);
    ui.label(bold(app.i18n.t("export-resolution")));
    const DPIS: [u32; 3] = [203, 300, 600];
    let items: Vec<_> = DPIS.iter().map(|d| (format!("{d} dpi"), None)).collect();
    let sel = DPIS.iter().position(|d| *d == f.dpi).unwrap_or(0);
    if let Some(i) = full(ui, &items, sel) {
        f.dpi = DPIS[i];
    }
    if records > 0 {
        ui.add_space(8.0);
        ui.label(bold(app.i18n.t("export-records")));
        let items = [
            (app.i18n.t("export-current"), None),
            (
                app.i18n
                    .t_args("export-all", &[("count", Arg::Num(records as f64))]),
                None,
            ),
        ];
        if let Some(i) = full(ui, &items, usize::from(f.all)) {
            f.all = i == 1;
        }
    }
    if f.pdf {
        ui.add_space(8.0);
        export_sheet(app, ui, &mut f.sheet);
    }
    ui.add_space(8.0);
    let l = ui.label(bold(app.i18n.t("export-path"))).id;
    ui.horizontal(|ui| {
        let w = ui.available_width() - 40.0;
        ui.add(
            egui::TextEdit::singleline(&mut f.path)
                .hint_text(app.i18n.t("export-path-hint"))
                .desired_width(w),
        )
        .labelled_by(l);
        if icons::button(ui, "folder", &app.i18n.t("export-browse"), false).clicked() {
            browse_export(app, f);
        }
    });
    let many_png = !f.pdf && f.all && records > 1;
    if many_png && !f.path.trim().is_empty() {
        ui.label(
            RichText::new(app.i18n.t_args(
                "export-files",
                &[
                    ("count", Arg::Num(records as f64)),
                    ("first", Arg::Str(&file_name(&f.target(Some(1))))),
                    ("last", Arg::Str(&file_name(&f.target(Some(records))))),
                ],
            ))
            .size(11.5)
            .color(theme::pal().muted),
        );
    }
}

/// The sheet options of a PDF export: page, grid, margins, gaps and the first cell. Core
/// checks the grid against the label, so the line below the fields is its answer.
fn export_sheet(app: &LabelyApp, ui: &mut Ui, f: &mut SheetForm) {
    let t = |key: &str| app.i18n.t(key);
    ui.checkbox(&mut f.on, t("export-sheet"))
        .on_hover_text(t("export-sheet-sub"));
    if !f.on {
        return;
    }
    let mm = |ui: &mut Ui, v: &mut f64, max: f64, label: egui::Id| {
        ui.add_sized(
            [88.0, 24.0],
            egui::DragValue::new(v)
                .range(0.0..=max)
                .speed(0.1)
                .max_decimals(2)
                .suffix(" mm"),
        )
        .labelled_by(label);
    };
    let auto = t("export-sheet-auto");
    let count = |ui: &mut Ui, v: &mut u32, label: egui::Id| {
        let auto = auto.clone();
        ui.add_sized(
            [88.0, 24.0],
            egui::DragValue::new(v)
                .range(0..=labely_core::sheet::MAX_CELLS_PER_SIDE)
                .speed(0.05)
                .custom_formatter(move |n, _| {
                    if n < 1.0 {
                        auto.clone()
                    } else {
                        format!("{n:.0}")
                    }
                }),
        )
        .labelled_by(label);
    };
    let small = |ui: &mut Ui, key: &str| {
        ui.label(RichText::new(t(key)).size(12.0).color(theme::pal().text2))
            .id
    };
    small(ui, "export-sheet-page");
    let pages = [
        ("A4".to_owned(), None),
        (t("export-sheet-letter"), None),
        (t("export-sheet-custom"), None),
    ];
    let picked = ui
        .scope(|ui| {
            ui.set_width(ui.available_width());
            widgets::segmented(ui, &pages, f.page.min(2))
        })
        .inner;
    if let Some(i) = picked {
        f.page = i;
    }
    egui::Grid::new("export-sheet")
        .num_columns(4)
        .spacing(vec2(10.0, 6.0))
        .show(ui, |ui| {
            if f.page >= 2 {
                let (min, max) = labely_core::sheet::PAGE_MM;
                let l = small(ui, "export-sheet-page-width");
                mm(ui, &mut f.page_width_mm, max, l);
                let l = small(ui, "export-sheet-page-height");
                mm(ui, &mut f.page_height_mm, max, l);
                f.page_width_mm = f.page_width_mm.max(min);
                f.page_height_mm = f.page_height_mm.max(min);
                ui.end_row();
            }
            let l = small(ui, "export-sheet-columns");
            count(ui, &mut f.columns, l);
            let l = small(ui, "export-sheet-rows");
            count(ui, &mut f.rows, l);
            ui.end_row();
            let l = small(ui, "export-sheet-gap-x");
            mm(ui, &mut f.gap_x_mm, 500.0, l);
            let l = small(ui, "export-sheet-gap-y");
            mm(ui, &mut f.gap_y_mm, 500.0, l);
            ui.end_row();
            if !f.centred {
                let l = small(ui, "export-sheet-margin-left");
                mm(ui, &mut f.margin_left_mm, 1000.0, l);
                let l = small(ui, "export-sheet-margin-top");
                mm(ui, &mut f.margin_top_mm, 1000.0, l);
                ui.end_row();
            }
            let l = small(ui, "export-sheet-start");
            ui.add_sized(
                [88.0, 24.0],
                egui::DragValue::new(&mut f.start)
                    .range(1..=10_000)
                    .speed(0.05),
            )
            .labelled_by(l)
            .on_hover_text(t("export-sheet-start-sub"));
            ui.end_row();
        });
    ui.checkbox(&mut f.centred, t("export-sheet-centre"));
    // What core makes of it for this label: the grid, or why it is refused.
    let layout = app.session.doc(None).and_then(|d| {
        let p: labely_core::sheet::SheetParams = serde_json::from_value(f.params()?).ok()?;
        Some(p.layout(d.label.width_mm, d.label.height_mm))
    });
    match layout {
        Some(Ok(l)) => ui.label(
            RichText::new(app.i18n.t_args(
                "export-sheet-summary",
                &[
                    ("columns", Arg::Num(f64::from(l.columns))),
                    ("rows", Arg::Num(f64::from(l.rows))),
                ],
            ))
            .size(11.5)
            .color(theme::pal().muted),
        ),
        Some(Err(e)) => ui.label(RichText::new(e.message).size(11.5).color(theme::pal().red)),
        None => ui.label(""),
    };
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Ask for the export target.
fn browse_export(app: &mut LabelyApp, f: &mut ExportForm) {
    let Some(picker) = crate::files::picker(app) else {
        return;
    };
    let ext = if f.pdf { "pdf" } else { "png" };
    let name = app
        .session
        .doc(None)
        .map_or_else(|| "label".to_owned(), |d| d.name.clone());
    if let Some(path) = picker.save(&ext.to_uppercase(), &[ext], &format!("{name}.{ext}")) {
        f.path = path.display().to_string();
    }
}

/// Start the export commands of the form on a worker thread.
fn start_export(app: &mut LabelyApp, f: &mut ExportForm, records: usize) {
    let steps: Vec<(&'static str, serde_json::Value)> = if f.pdf {
        let mut p = json!({"path": f.target(None), "dpi": f.dpi});
        if records > 0 && !f.all {
            p["records"] = json!(app.doc_view().record.clamp(1, records).to_string());
        }
        if let Some(sheet) = f.sheet.params() {
            p["sheet"] = sheet;
        }
        vec![("export.pdf", p)]
    } else if f.all && records > 1 {
        (1..=records)
            .map(|r| {
                let p = json!({"path": f.target(Some(r)), "dpi": f.dpi, "record": r});
                ("export.png", p)
            })
            .collect()
    } else {
        let p =
            json!({"path": f.target(None), "dpi": f.dpi, "record": app.doc_view().record.max(1)});
        vec![("export.png", p)]
    };
    // The first failure ends it.
    let write = move |mut session: labely_core::Session| {
        steps
            .into_iter()
            .map(|(id, p)| session.execute(id, p))
            .find(|env| !env.ok)
    };
    f.job = work::start(app, Kind::Export, write, exported);
}

/// The export `id` ended, with the envelope of the command that failed, if any.
fn exported(app: &mut LabelyApp, id: u64, failed: Option<labely_core::Envelope>) {
    if let Some(env) = failed {
        crate::devices::report(app, &env);
        // A quit that waited would take the message with it.
        if app.ui.quit.take().is_some() {
            app.ui.dialog = None;
        }
        return;
    }
    app.set_status(app.i18n.t("status-exported"), false);
    if matches!(&app.ui.dialog, Some(Dialog::Export(f)) if f.job == Some(id)) {
        app.ui.dialog = app.ui.dialog_next.pop_front();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_targets() {
        let f = super::ExportForm {
            pdf: false,
            dpi: 300,
            all: true,
            path: "/x/Tag.png".into(),
            sheet: super::SheetForm::default(),
            job: None,
        };
        assert_eq!(f.target(None), "/x/Tag.png");
        // The record suffix rebuilds the file name, so it uses the platform separator.
        let expected = std::path::Path::new("/x").join("Tag-007.png");
        assert_eq!(f.target(Some(7)), expected.display().to_string());
        let f = super::ExportForm {
            path: "/x/Tag-{record}".into(),
            ..f
        };
        assert_eq!(f.target(Some(12)), "/x/Tag-012.png");
        let f = super::ExportForm {
            pdf: true,
            path: "/x/Tag.png".into(),
            ..f
        };
        assert_eq!(f.target(None), "/x/Tag.pdf");
    }

    /// The sheet of the export form is the `sheet` of `export.pdf`: off sends none, and what
    /// is left automatic is left out.
    #[test]
    fn sheet_form_params() {
        let mut f = super::SheetForm::default();
        assert_eq!(f.params(), None);
        f.on = true;
        assert_eq!(
            f.params(),
            Some(serde_json::json!({"page": "a4", "gap_x_mm": 0.0, "gap_y_mm": 0.0, "start": 1}))
        );
        let f = super::SheetForm {
            page: 2,
            page_width_mm: 100.0,
            page_height_mm: 150.0,
            rows: 4,
            columns: 2,
            centred: false,
            margin_top_mm: 5.0,
            margin_left_mm: 7.5,
            gap_x_mm: 2.0,
            start: 3,
            ..f
        };
        let p = f.params().unwrap_or_default();
        assert_eq!(
            p,
            serde_json::json!({
                "page": "custom", "page_width_mm": 100.0, "page_height_mm": 150.0, "rows": 4,
                "columns": 2, "margin_top_mm": 5.0, "margin_left_mm": 7.5, "gap_x_mm": 2.0,
                "gap_y_mm": 0.0, "start": 3,
            })
        );
        // Core takes exactly these names.
        assert!(serde_json::from_value::<labely_core::sheet::SheetParams>(p).is_ok());
    }
}
