//! `doc.*` commands (except `doc.check`, in `render`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::check_mm;
use crate::command::{Command, CommandError, CommandMeta, Ctx};
use crate::document::{Document, FitLength, LabelSpec, MediaType, Tail, TailSide};
use crate::file::{self, FileError};
use crate::session::OpenDoc;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewParams {
    /// Document name (default `Untitled`).
    #[serde(default)]
    pub name: Option<String>,
    /// Label width across the printhead, mm.
    pub width_mm: f64,
    /// Label length along the feed, mm.
    pub height_mm: f64,
    #[serde(default)]
    pub corner_radius_mm: Option<f64>,
    /// Label stock (default `gap`).
    #[serde(default)]
    pub media: Option<MediaType>,
    /// Printer model id, e.g. `niimbot.b21_pro`; sets the preview/check dpi.
    #[serde(default)]
    pub printer_model: Option<String>,
    /// Print density; the model default is used when absent.
    #[serde(default)]
    pub density: Option<u8>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DocIdOutput {
    /// Id of the document, usable as `doc_id` in other commands.
    pub doc_id: String,
}

pub(crate) fn validate_label(l: &LabelSpec) -> Result<(), CommandError> {
    check_mm("width_mm", l.width_mm, true)?;
    check_mm("height_mm", l.height_mm, true)?;
    check_mm("corner_radius_mm", l.corner_radius_mm, false)?;
    if l.corner_radius_mm < 0.0 {
        return Err(CommandError::bad_params("`corner_radius_mm` must be >= 0")
            .with_param("corner_radius_mm"));
    }
    if let Some(f) = &l.fit_length {
        check_mm("fit_min_mm", f.min_mm, true)?;
        check_mm("fit_max_mm", f.max_mm, true)?;
        check_mm("fit_margin_mm", f.margin_mm, false)?;
        if f.margin_mm < 0.0 {
            return Err(CommandError::bad_params("`fit_margin_mm` must be >= 0")
                .with_param("fit_margin_mm"));
        }
        if f.min_mm > f.max_mm {
            return Err(CommandError::bad_params(format!(
                "`fit_min_mm` ({}) must not be above `fit_max_mm` ({})",
                f.min_mm, f.max_mm
            ))
            .with_param("fit_min_mm"));
        }
    }
    if let Some(t) = &l.tail {
        check_mm("tail_length_mm", t.length_mm, true)?;
        let (axis, size) = if t.side.along_height() {
            ("height_mm", l.height_mm)
        } else {
            ("width_mm", l.width_mm)
        };
        if t.length_mm >= size {
            return Err(CommandError::bad_params(format!(
                "`tail_length_mm` ({}) must be shorter than the label's {axis} ({size})",
                t.length_mm
            ))
            .with_param("tail_length_mm")
            .with_hint("the tail is part of the label: shorten it or enlarge the label"));
        }
        if l.active_fit().is_some() {
            return Err(CommandError::bad_params(
                "a label with a tail cannot fit its length to the content",
            )
            .with_param("tail_length_mm")
            .with_hint("switch fit_length off, or remove the tail with tail_length_mm: 0"));
        }
    }
    Ok(())
}

/// `doc.new`
#[derive(Debug)]
pub struct DocNew;

impl Command for DocNew {
    const ID: &'static str = "doc.new";
    type Params = NewParams;
    type Output = DocIdOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "New document",
            "Create an empty label document and make it active. Sizes in mm (width across the \
             printhead, height along the feed). Returns {doc_id}.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: NewParams) -> Result<DocIdOutput, CommandError> {
        let label = LabelSpec {
            width_mm: p.width_mm,
            height_mm: p.height_mm,
            corner_radius_mm: p.corner_radius_mm.unwrap_or(0.0),
            media: p.media.unwrap_or_default(),
            printer_model: p.printer_model.filter(|s| !s.is_empty()),
            density: p.density,
            fit_length: None,
            tail: None,
        };
        validate_label(&label)?;
        let doc = Document::new(p.name.unwrap_or_else(|| "Untitled".to_owned()), label);
        let doc_id = ctx.session().state.add_doc(OpenDoc::new(doc, None));
        Ok(DocIdOutput { doc_id })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenParams {
    /// Path of a `.labely` file, a NiimBlue label/template export (`.json`) or a ZPL
    /// label (`.zpl`).
    pub path: String,
    /// Dots per inch of a NiimBlue export or ZPL label (default 203; 300 for 300 dpi
    /// printers). The file does not record it. Ignored for `.labely` files.
    #[serde(default)]
    pub dpi: Option<f64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct OpenOutput {
    pub doc_id: String,
    pub name: String,
}

pub(crate) fn file_error(e: FileError) -> CommandError {
    match e {
        FileError::Read { ref source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
            CommandError::not_found(e.to_string()).with_param("path")
        }
        FileError::Write { .. } => CommandError::internal(e.to_string())
            .with_param("path")
            .with_hint("check the directory exists and is writable"),
        _ => CommandError::bad_params(e.to_string()).with_param("path"),
    }
}

/// `doc.open`
#[derive(Debug)]
pub struct DocOpen;

impl Command for DocOpen {
    const ID: &'static str = "doc.open";
    type Params = OpenParams;
    type Output = OpenOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Open document",
            "Open a `.labely` file as a new document and make it active. A NiimBlue label or \
             template export (JSON) or a ZPL label is imported instead: it opens unsaved, \
             warnings name what did not come across, and `dpi` (default 203) sizes it. \
             Returns {doc_id, name}.",
        )
        .undoable(false)
        .standalone()
    }

    fn run(ctx: &mut Ctx<'_>, p: OpenParams) -> Result<OpenOutput, CommandError> {
        if let Some(dpi) = p.dpi
            && !(dpi.is_finite() && (100.0..=1200.0).contains(&dpi))
        {
            return Err(
                CommandError::bad_params(format!("`dpi` must be 100 … 1200, got {dpi}"))
                    .with_param("dpi"),
            );
        }
        let path = ctx.check_path("path", &p.path, false)?;
        let opened = file::open(&path, p.dpi).map_err(|e| {
            let err = file_error(e);
            let is_pdf = path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("pdf"));
            if is_pdf {
                err.with_hint("a PDF page is placed as an image: element.add_pdf_page")
            } else {
                err
            }
        })?;
        let (doc, saved_path) = match opened {
            file::Opened::Labely(doc) => {
                if p.dpi.is_some() {
                    ctx.warn("`dpi` applies only to NiimBlue and ZPL files and was ignored");
                }
                (doc, Some(std::path::PathBuf::from(&p.path)))
            }
            file::Opened::NiimBlue(im) => imported(ctx, "NiimBlue", p.dpi, im),
            file::Opened::Zpl(im) => imported(ctx, "ZPL", p.dpi, im),
        };
        let name = doc.name.clone();
        let doc_id = ctx.session().state.add_doc(OpenDoc::new(doc, saved_path));
        Ok(OpenOutput { doc_id, name })
    }
}

/// Report an imported document's dpi and warnings; it opens without a path.
fn imported(
    ctx: &mut Ctx<'_>,
    from: &str,
    dpi: Option<f64>,
    im: file::Import,
) -> (Document, Option<std::path::PathBuf>) {
    ctx.warn(format!(
        "imported from {from} at {} dpi; save it as a .labely file to keep it",
        dpi.unwrap_or(file::niimblue::DEFAULT_DPI).round()
    ));
    for w in im.warnings {
        ctx.warn(w);
    }
    (im.doc, None)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveParams {
    #[serde(default)]
    pub doc_id: Option<String>,
    /// Target path; defaults to where the document was opened or last saved.
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveOutput {
    pub path: String,
    pub bytes: usize,
}

/// `doc.save`
#[derive(Debug)]
pub struct DocSave;

impl Command for DocSave {
    const ID: &'static str = "doc.save";
    type Params = SaveParams;
    type Output = SaveOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Save document",
            "Write the document as pretty `.labely` JSON. `path` defaults to the file it was \
             opened from or last saved to.",
        )
        .undoable(false)
        .journal(false)
        .side_effects()
    }

    fn run(ctx: &mut Ctx<'_>, p: SaveParams) -> Result<SaveOutput, CommandError> {
        let id = ctx.doc_id(p.doc_id.as_deref())?;
        let stored = ctx.session.state.docs.get(&id).and_then(|o| o.path.clone());
        let path = match (p.path, stored) {
            (Some(p), _) => std::path::PathBuf::from(p),
            (None, Some(p)) => p,
            (None, None) => {
                return Err(
                    CommandError::bad_params("this document has never been saved")
                        .with_param("path")
                        .with_hint("pass path, e.g. \"label.labely\""),
                );
            }
        };
        let target = ctx.check_path("path", &path.to_string_lossy(), true)?;
        let open = ctx
            .session()
            .state
            .docs
            .get_mut(&id)
            .ok_or_else(CommandError::no_document)?;
        let bytes = file::save(&open.doc, &target).map_err(file_error)?;
        open.saved = Some(open.doc.clone());
        open.path = Some(path.clone());
        Ok(SaveOutput {
            path: path.display().to_string(),
            bytes,
        })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocIdParams {
    /// Document id; defaults to the active document.
    #[serde(default)]
    pub doc_id: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CloseOutput {
    pub closed: String,
    /// The new active document, if any remain open.
    pub active: Option<String>,
}

/// `doc.close`
#[derive(Debug)]
pub struct DocClose;

impl Command for DocClose {
    const ID: &'static str = "doc.close";
    type Params = DocIdParams;
    type Output = CloseOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Close document",
            "Close a document (default: active) and drop its history. Unsaved changes are lost; \
             a warning says so.",
        )
        .undoable(false)
        .standalone()
    }

    fn run(ctx: &mut Ctx<'_>, p: DocIdParams) -> Result<CloseOutput, CommandError> {
        let id = ctx.doc_id(p.doc_id.as_deref())?;
        let state = &mut ctx.session().state;
        let open = state
            .docs
            .remove(&id)
            .ok_or_else(CommandError::no_document)?;
        if state.active.as_deref() == Some(id.as_str()) {
            state.active = state.docs.keys().next_back().cloned();
        }
        if state.coalesce.as_ref().is_some_and(|(d, _)| *d == id) {
            state.coalesce = None;
        }
        let active = state.active.clone();
        if open.dirty() && (open.saved.is_some() || open.doc.elements().next().is_some()) {
            ctx.warn(format!("{id} was closed with unsaved changes"));
        }
        Ok(CloseOutput { closed: id, active })
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GetOutput {
    pub doc_id: String,
    /// File the document was opened from or last saved to.
    pub path: Option<String>,
    /// Changed since the last open/save (always true for never-saved documents).
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    /// The full `.labely` document. Units are mm.
    pub document: Document,
}

/// `doc.get`
#[derive(Debug)]
pub struct DocGet;

impl Command for DocGet {
    const ID: &'static str = "doc.get";
    type Params = DocIdParams;
    type Output = GetOutput;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "Get document",
            "Return the full document JSON (units mm, elements with ids) plus doc_id, path, \
             dirty and undo/redo availability.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: DocIdParams) -> Result<GetOutput, CommandError> {
        let id = ctx.doc_id(p.doc_id.as_deref())?;
        let open = ctx
            .session()
            .state
            .docs
            .get(&id)
            .ok_or_else(CommandError::no_document)?;
        Ok(GetOutput {
            doc_id: id,
            path: open.path.as_ref().map(|p| p.display().to_string()),
            dirty: open.dirty(),
            can_undo: !open.undo.is_empty(),
            can_redo: !open.redo.is_empty(),
            document: (*open.doc).clone(),
        })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLabelParams {
    #[serde(default)]
    pub doc_id: Option<String>,
    /// Document name.
    #[serde(default)]
    pub name: Option<String>,
    /// Label width across the printhead, mm.
    #[serde(default)]
    pub width_mm: Option<f64>,
    /// Label length along the feed, mm.
    #[serde(default)]
    pub height_mm: Option<f64>,
    #[serde(default)]
    pub corner_radius_mm: Option<f64>,
    #[serde(default)]
    pub media: Option<MediaType>,
    /// Printer model id; empty string clears it.
    #[serde(default)]
    pub printer_model: Option<String>,
    /// Print density; 0 clears it (model default).
    #[serde(default)]
    pub density: Option<u8>,
    /// Fit the length to the content of each label: true switches it on, false off. Only
    /// for `continuous` media. The label then ends `fit_margin_mm` after its last printed
    /// dot, per record, and `height_mm` is the length of the design only.
    #[serde(default)]
    pub fit_length: Option<bool>,
    /// Shortest fitted label, mm (default 10).
    #[serde(default)]
    pub fit_min_mm: Option<f64>,
    /// Longest fitted label, mm (default 300); content after it is cut off.
    #[serde(default)]
    pub fit_max_mm: Option<f64>,
    /// Blank feed after the last printed dot of a fitted label, mm (default 2).
    #[serde(default)]
    pub fit_margin_mm: Option<f64>,
    /// Depth of the cable-label tail, mm: blank media at one edge that wraps around the
    /// cable, part of the label size. 0 removes the tail.
    #[serde(default)]
    pub tail_length_mm: Option<f64>,
    /// Edge the tail is on (default `bottom` for a new tail): `top` and `bottom` take it
    /// from the height, `left` and `right` from the width.
    #[serde(default)]
    pub tail_side: Option<TailSide>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SetLabelOutput {
    pub label: LabelSpec,
}

/// `doc.set_label`
#[derive(Debug)]
pub struct DocSetLabel;

impl Command for DocSetLabel {
    const ID: &'static str = "doc.set_label";
    type Params = SetLabelParams;
    type Output = SetLabelOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Label settings",
            "Change label stock settings; only the given fields change. Sizes in mm. \
             printer_model \"\" and density 0 clear those fields. fit_length: true makes a \
             `continuous` label as long as its content, per record: it ends fit_margin_mm \
             (default 2) after the last printed dot, between fit_min_mm (default 10) and \
             fit_max_mm (default 300). Preview, export and print use the fitted length; \
             height_mm stays the length of the design. tail_length_mm and tail_side give a \
             cable label a tail: a blank strip at one edge (default bottom) that wraps around \
             the cable; it is part of width_mm × height_mm and doc.check reports content in \
             it (in_tail). tail_length_mm 0 removes it. A tail and fit_length exclude each \
             other.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: SetLabelParams) -> Result<SetLabelOutput, CommandError> {
        let doc = ctx.doc_mut(p.doc_id.as_deref())?;
        let l = &mut doc.label;
        if let Some(v) = p.width_mm {
            l.width_mm = v;
        }
        if let Some(v) = p.height_mm {
            l.height_mm = v;
        }
        if let Some(v) = p.corner_radius_mm {
            l.corner_radius_mm = v;
        }
        if let Some(v) = p.media {
            l.media = v;
        }
        if let Some(v) = p.printer_model {
            l.printer_model = (!v.is_empty()).then_some(v);
        }
        if let Some(v) = p.density {
            l.density = (v != 0).then_some(v);
        }
        if p.fit_length == Some(false) {
            l.fit_length = None;
        }
        let fit_given = [
            ("fit_min_mm", p.fit_min_mm),
            ("fit_max_mm", p.fit_max_mm),
            ("fit_margin_mm", p.fit_margin_mm),
        ];
        if p.fit_length == Some(true) || (p.fit_length.is_none() && l.fit_length.is_some()) {
            if p.fit_length == Some(true) && l.media != MediaType::Continuous {
                return Err(CommandError::bad_params(
                    "the length can only be fitted to the content on continuous media",
                )
                .with_param("fit_length")
                .with_hint("pass media: \"continuous\" too, or leave fit_length out"));
            }
            let f = l.fit_length.get_or_insert_with(FitLength::default);
            if let Some(v) = p.fit_min_mm {
                f.min_mm = v;
            }
            if let Some(v) = p.fit_max_mm {
                f.max_mm = v;
            }
            if let Some(v) = p.fit_margin_mm {
                f.margin_mm = v;
            }
        } else if let Some((name, _)) = fit_given.iter().find(|(_, v)| v.is_some()) {
            return Err(CommandError::bad_params(format!(
                "`{name}` needs the length fit switched on"
            ))
            .with_param(*name)
            .with_hint("pass fit_length: true in the same call"));
        }
        match (p.tail_length_mm, p.tail_side) {
            (Some(0.0), side) => {
                if side.is_some() {
                    return Err(CommandError::bad_params(
                        "`tail_side` cannot be set while removing the tail",
                    )
                    .with_param("tail_side"));
                }
                l.tail = None;
            }
            (Some(len), side) => {
                if len < 0.0 {
                    return Err(CommandError::bad_params("`tail_length_mm` must be >= 0")
                        .with_param("tail_length_mm"));
                }
                let old = l.tail.map(|t| t.side).unwrap_or_default();
                l.tail = Some(Tail {
                    side: side.unwrap_or(old),
                    length_mm: len,
                });
            }
            (None, Some(side)) => match l.tail.as_mut() {
                Some(t) => t.side = side,
                None => {
                    return Err(CommandError::bad_params("`tail_side` needs a tail")
                        .with_param("tail_side")
                        .with_hint("pass tail_length_mm in the same call"));
                }
            },
            (None, None) => {}
        }
        if p.fit_length == Some(true) && l.tail.is_some() && l.active_fit().is_some() {
            return Err(CommandError::bad_params(
                "a label with a tail cannot fit its length to the content",
            )
            .with_param("fit_length")
            .with_hint("remove the tail with tail_length_mm: 0 first"));
        }
        validate_label(l)?;
        let label = l.clone();
        if let Some(name) = p.name {
            doc.name = name;
        }
        Ok(SetLabelOutput { label })
    }
}

/// Numeric suffix of a `doc{n}` id, for listing in open order.
fn doc_number(id: &str) -> u64 {
    id.strip_prefix("doc")
        .and_then(|n| n.parse().ok())
        .unwrap_or(u64::MAX)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListParams {}

#[derive(Debug, Serialize, JsonSchema)]
pub struct OpenDocInfo {
    pub doc_id: String,
    pub name: String,
    pub path: Option<String>,
    pub dirty: bool,
    pub active: bool,
}

/// The open documents in the order they were opened: what `doc.list` returns, read straight
/// from the session. A frontend that draws its tabs every frame uses this instead of
/// executing the command.
pub fn open_docs(session: &crate::session::Session) -> Vec<OpenDocInfo> {
    let state = &session.state;
    let mut docs: Vec<OpenDocInfo> = state
        .docs
        .iter()
        .map(|(id, open)| OpenDocInfo {
            doc_id: id.clone(),
            name: open.doc.name.clone(),
            path: open.path.as_ref().map(|p| p.display().to_string()),
            dirty: open.dirty(),
            active: state.active.as_deref() == Some(id.as_str()),
        })
        .collect();
    docs.sort_by_key(|d| doc_number(&d.doc_id));
    docs
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListOutput {
    /// Open documents in the order they were opened.
    pub docs: Vec<OpenDocInfo>,
}

/// `doc.list`
#[derive(Debug)]
pub struct DocList;

impl Command for DocList {
    const ID: &'static str = "doc.list";
    type Params = ListParams;
    type Output = ListOutput;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "Open documents",
            "List the open documents in the order they were opened: doc_id, name, path, \
             dirty and which one is active.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, _p: ListParams) -> Result<ListOutput, CommandError> {
        Ok(ListOutput {
            docs: open_docs(ctx.session()),
        })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivateParams {
    pub doc_id: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActivateOutput {
    pub active: String,
}

/// `doc.activate`
#[derive(Debug)]
pub struct DocActivate;

impl Command for DocActivate {
    const ID: &'static str = "doc.activate";
    type Params = ActivateParams;
    type Output = ActivateOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Switch document",
            "Make an open document the active one; commands without doc_id then act on it.",
        )
        .undoable(false)
    }

    fn run(ctx: &mut Ctx<'_>, p: ActivateParams) -> Result<ActivateOutput, CommandError> {
        let id = ctx.doc_id(Some(&p.doc_id))?;
        let state = &mut ctx.session().state;
        if state.active.as_deref() != Some(id.as_str()) {
            state.active = Some(id.clone());
            state.coalesce = None;
        }
        Ok(ActivateOutput { active: id })
    }
}

/// Turn direction for `doc.rotate_label`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    /// A quarter turn clockwise.
    #[default]
    Cw,
    /// A quarter turn anticlockwise.
    Ccw,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RotateLabelParams {
    #[serde(default)]
    pub doc_id: Option<String>,
    /// Quarter-turn direction (default `cw`).
    #[serde(default)]
    pub direction: Option<Turn>,
    /// Turn the elements with the paper (default true). With false only the label size swaps.
    #[serde(default)]
    pub rotate_content: Option<bool>,
}

/// `doc.rotate_label`
#[derive(Debug)]
pub struct DocRotateLabel;

impl Command for DocRotateLabel {
    const ID: &'static str = "doc.rotate_label";
    type Params = RotateLabelParams;
    type Output = SetLabelOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Rotate label paper",
            "Turn the label a quarter turn (direction cw or ccw): width and height swap. With \
             rotate_content (default true) every element turns with it about the label, so the \
             design keeps its look; with false the elements stay where they are.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: RotateLabelParams) -> Result<SetLabelOutput, CommandError> {
        let doc = ctx.doc_mut(p.doc_id.as_deref())?;
        let cw = p.direction.unwrap_or_default() == Turn::Cw;
        doc.rotate_label(cw, p.rotate_content.unwrap_or(true));
        validate_label(&doc.label)?;
        Ok(SetLabelOutput {
            label: doc.label.clone(),
        })
    }
}
