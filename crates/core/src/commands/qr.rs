//! 2D code content helpers for agents and the phone editors: `qr.parse`, `qr.build`
//! (ADR-0060).
//!
//! Both are queries over [`crate::qr`]: they read no document. The studio calls the same
//! functions directly.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError, CommandMeta, Ctx};
use crate::qr::{self, Content, Problem};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParseParams {
    /// The `data` of a code2d element.
    pub data: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ParseOutput {
    /// The fields read from the data; `kind` is `text` when the data is none of the known forms.
    pub content: Content,
    /// `qr.build` of `content` gives the data back unchanged. When false, rebuilding drops
    /// parts the fields do not show, so rewrite the data only when a field really changes.
    pub exact: bool,
    /// No problem is an error.
    pub ok: bool,
    /// Field problems: `kind` is empty, email, phone (errors), ssid_length or
    /// password_length (warnings); `field` names the field of `content`.
    pub problems: Vec<Problem>,
}

/// `qr.parse`
#[derive(Debug)]
pub struct QrParse;

impl Command for QrParse {
    const ID: &'static str = "qr.parse";
    type Params = ParseParams;
    type Output = ParseOutput;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "Read 2D code content",
            "Read the data of a QR, Data Matrix or Aztec code as a content type: wifi \
             (WIFI:T:…;S:…;P:…;;), contact (vCard or MECARD), email (mailto: or MATMSG:), phone \
             (tel:), sms (SMSTO: or sms:), url (http/https) or else text. Returns {content: \
             {kind, …fields}, exact, ok, problems}. Pass `content` to qr.build after changing a \
             field.",
        )
    }

    fn run(_ctx: &mut Ctx<'_>, p: ParseParams) -> Result<ParseOutput, CommandError> {
        let parsed = qr::parse(&p.data);
        let problems = qr::check(&parsed.content);
        Ok(ParseOutput {
            ok: !problems.iter().any(Problem::is_error),
            content: parsed.content,
            exact: parsed.exact,
            problems,
        })
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct BuildOutput {
    /// The string for `data` of a code2d element.
    pub data: String,
    /// No problem is an error.
    pub ok: bool,
    /// Field problems, as in qr.parse.
    pub problems: Vec<Problem>,
}

/// `qr.build`
#[derive(Debug)]
pub struct QrBuild;

impl Command for QrBuild {
    const ID: &'static str = "qr.build";
    type Params = Content;
    type Output = BuildOutput;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "Build 2D code content",
            "Build the data of a QR, Data Matrix or Aztec code from a content type and its \
             fields, escaped: kind wifi (ssid, password, security wpa|wep|nopass, hidden) → \
             WIFI:T:WPA;S:…;P:…;;, contact (name, organisation, phone, email, address) → vCard \
             3.0, email (email, subject, message) → mailto:, phone (phone) → tel:, sms (phone, \
             message) → SMSTO:, url (url; https:// added without a scheme) or text (text). \
             Returns {data, ok, problems}; set `data` with element.set_props.",
        )
    }

    fn run(_ctx: &mut Ctx<'_>, p: Content) -> Result<BuildOutput, CommandError> {
        let problems = qr::check(&p);
        Ok(BuildOutput {
            data: qr::build(&p),
            ok: !problems.iter().any(Problem::is_error),
            problems,
        })
    }
}
