//! `doc.share_link`, `doc.open_link`: a document as a `labely://` link (ADR-0057).

use base64::Engine;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::doc::OpenOutput;
use super::render::render_error;
use crate::command::{Command, CommandError, CommandMeta, Ctx};
use crate::document::{Document, Element, LabelSpec};
use crate::services::RenderOptions;
use crate::session::OpenDoc;
use crate::share::{self, MAX_LINK_BYTES, MAX_QR_BYTES, ShareError};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareLinkParams {
    #[serde(default)]
    pub doc_id: Option<String>,
    /// Also draw the link as a QR code PNG (default false); only when it fits a QR code.
    #[serde(default)]
    pub qr_png: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ShareLinkOutput {
    /// The `labely://open#v1.…` link; absent when it is longer than `link_limit`.
    pub url: Option<String>,
    /// Length of the link in bytes.
    pub bytes: usize,
    /// The link is at most `link_limit` bytes: it can be shared as text.
    pub fits_link: bool,
    /// The link is at most `qr_limit` bytes: it can be shared as a QR code.
    pub fits_qr: bool,
    pub link_limit: usize,
    pub qr_limit: usize,
    /// The QR code as a 1-bit PNG with its quiet zone, when `qr_png` was asked and it fits.
    pub qr_png_base64: Option<String>,
}

/// `doc.share_link`
#[derive(Debug)]
pub struct DocShareLink;

impl Command for DocShareLink {
    const ID: &'static str = "doc.share_link";
    type Params = ShareLinkParams;
    type Output = ShareLinkOutput;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "Share as link",
            "Encode the document (default: active) as a `labely://open#v1.…` link that \
             doc.open_link opens: compact .labely JSON, deflated, base64url. Returns {url, \
             bytes, fits_link, fits_qr, link_limit, qr_limit}. url is absent over link_limit \
             (16 KiB); a QR code holds up to qr_limit (1370) bytes. Embedded images rarely \
             fit: share the file instead. qr_png: true adds qr_png_base64.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: ShareLinkParams) -> Result<ShareLinkOutput, CommandError> {
        let doc = ctx.doc_arc(p.doc_id.as_deref())?;
        let url = share::encode(&doc).map_err(|e| CommandError::internal(e.to_string()))?;
        let bytes = url.len();
        let fits_link = bytes <= MAX_LINK_BYTES;
        let fits_qr = bytes <= MAX_QR_BYTES;
        let qr_png_base64 = match (p.qr_png.unwrap_or(false), fits_qr) {
            (true, true) => Some(qr_png(ctx, &url)?),
            (true, false) => {
                ctx.warn(format!(
                    "the link is {bytes} bytes, more than a QR code holds ({MAX_QR_BYTES})"
                ));
                None
            }
            _ => None,
        };
        if !fits_link {
            ctx.warn(format!(
                "the document is too large for a link ({bytes} bytes); share the .labely file"
            ));
        }
        Ok(ShareLinkOutput {
            url: fits_link.then_some(url),
            bytes,
            fits_link,
            fits_qr,
            link_limit: MAX_LINK_BYTES,
            qr_limit: MAX_QR_BYTES,
            qr_png_base64,
        })
    }
}

/// Side of the QR picture, mm, and the quiet zone around the code.
const QR_SIDE_MM: f64 = 50.0;
const QR_QUIET_MM: f64 = 4.0;
const QR_DPI: u32 = 400;

/// Draw `url` as a QR code (error correction M) with the session's renderer.
fn qr_png(ctx: &Ctx<'_>, url: &str) -> Result<String, CommandError> {
    let label = LabelSpec {
        width_mm: QR_SIDE_MM,
        height_mm: QR_SIDE_MM,
        ..LabelSpec::default()
    };
    let mut doc = Document::new("QR", label);
    let element: Element = serde_json::from_value(serde_json::json!({
        "id": 1, "type": "code2d", "symbology": "qr", "ecc": "M", "data": url,
        "x_mm": QR_QUIET_MM, "y_mm": QR_QUIET_MM,
        "width_mm": QR_SIDE_MM - 2.0 * QR_QUIET_MM, "height_mm": QR_SIDE_MM - 2.0 * QR_QUIET_MM,
    }))
    .map_err(|e| CommandError::internal(e.to_string()))?;
    if let Some(page) = doc.pages.first_mut() {
        page.elements.push(element);
    }
    doc.next_id = 2;
    let renderer = ctx.services().renderer.clone();
    let out = renderer
        .render(&doc, &RenderOptions::at_dpi(QR_DPI))
        .map_err(render_error)?;
    let png = renderer.to_png(&out.bitmap).map_err(render_error)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenLinkParams {
    /// A `labely://open#v1.…` link from doc.share_link (or its `v1.…` part).
    pub url: String,
}

fn share_error(e: ShareError) -> CommandError {
    let err = CommandError::bad_params(e.to_string()).with_param("url");
    match e {
        ShareError::NotALink => err.with_hint("paste the whole labely://open#… link"),
        ShareError::Damaged(_) => err.with_hint("the link was cut off or changed: copy it again"),
        _ => err,
    }
}

/// `doc.open_link`
#[derive(Debug)]
pub struct DocOpenLink;

impl Command for DocOpenLink {
    const ID: &'static str = "doc.open_link";
    type Params = OpenLinkParams;
    type Output = OpenOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Open link",
            "Open a `labely://open#v1.…` link (doc.share_link) as a new unsaved document and \
             make it active; it never touches a file. The link is checked like a .labely \
             file. Returns {doc_id, name}.",
        )
        .undoable(false)
        .standalone()
    }

    fn run(ctx: &mut Ctx<'_>, p: OpenLinkParams) -> Result<OpenOutput, CommandError> {
        let doc = share::decode(&p.url).map_err(share_error)?;
        let name = doc.name.clone();
        ctx.warn("opened from a link; save it as a .labely file to keep it");
        let doc_id = ctx.session().state.add_doc(OpenDoc::new(doc, None));
        Ok(OpenOutput { doc_id, name })
    }
}
