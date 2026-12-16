//! The `Command` trait, its metadata, errors and the execution context (ADR-0004).

use std::sync::Arc;

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::document::{Document, Element, ElementId};
use crate::services::{DeviceError, Services};
use crate::session::Session;

/// What a command does; decides undo and batch behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CommandKind {
    /// Reads state; pushes no undo step and writes nothing on disk.
    Query,
    /// Changes a document, or writes a file or a library on disk (`has_side_effects`); one
    /// undo step when `undoable`.
    Edit,
    /// Talks to a printer; pushes no undo step and is refused inside atomic batches unless it
    /// only reads.
    Device,
    /// Changes view state only (selection, zoom, panels); never touches a document.
    Ui,
}

/// Static description of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CommandMeta {
    /// Short human label, e.g. for menus.
    pub label: &'static str,
    /// Agent-facing description; states units and defaults.
    pub description: &'static str,
    pub kind: CommandKind,
    /// Recorded in the session journal on success.
    pub journal: bool,
    /// The session snapshots changed documents and pushes one undo step.
    pub undoable: bool,
    /// Menu the studio lists the command under, e.g. `file`, `edit`, `insert`.
    pub menu: Option<&'static str>,
    /// Default shortcut, e.g. `Ctrl+Z` (`Ctrl` is Cmd on macOS).
    pub shortcut: Option<&'static str>,
    /// Makes a printer feed or print, so the session policy must allow printing
    /// (`Policy::allow_print`).
    pub needs_print: bool,
    /// Talks to a printer, a transport or the print queue. Set by [`CommandMeta::device`].
    pub touches_device: bool,
    /// A device command that only reads: it changes nothing on a printer, a transport or the
    /// print queue, so a rollback has nothing to take back and it may run inside an atomic
    /// batch. Meaningful with `touches_device` only; see [`CommandMeta::read_only`].
    pub read_only: bool,
    /// Writes a file or a library on disk, which a session rollback cannot take back.
    pub has_side_effects: bool,
    /// Changes the open documents or the history itself, or is a batch: it never runs as a
    /// step of an atomic batch.
    pub standalone: bool,
    /// Blocks on a printer or on the print queue, so `execute_shared` runs it on a detached
    /// copy of the session, outside the session lock. It must not change session state.
    pub detached: bool,
}

impl CommandMeta {
    /// Read-only command. One that writes a file is an [`CommandMeta::edit`] with
    /// `.undoable(false).journal(false).side_effects()`, not a query.
    pub const fn query(label: &'static str, description: &'static str) -> Self {
        Self {
            label,
            description,
            kind: CommandKind::Query,
            journal: false,
            undoable: false,
            menu: None,
            shortcut: None,
            needs_print: false,
            touches_device: false,
            read_only: false,
            has_side_effects: false,
            standalone: false,
            detached: false,
        }
    }

    /// Document edit: journaled and undoable.
    pub const fn edit(label: &'static str, description: &'static str) -> Self {
        Self {
            label,
            description,
            kind: CommandKind::Edit,
            journal: true,
            undoable: true,
            menu: None,
            shortcut: None,
            needs_print: false,
            touches_device: false,
            read_only: false,
            has_side_effects: false,
            standalone: false,
            detached: false,
        }
    }

    /// Device command: not journaled, not undoable, `touches_device`. Add
    /// [`CommandMeta::read_only`] when it only reads.
    pub const fn device(label: &'static str, description: &'static str) -> Self {
        Self {
            label,
            description,
            kind: CommandKind::Device,
            journal: false,
            undoable: false,
            menu: None,
            shortcut: None,
            needs_print: false,
            touches_device: true,
            read_only: false,
            has_side_effects: false,
            standalone: false,
            detached: false,
        }
    }

    /// View-state command: not journaled, not undoable.
    pub const fn ui(label: &'static str, description: &'static str) -> Self {
        Self {
            label,
            description,
            kind: CommandKind::Ui,
            journal: false,
            undoable: false,
            menu: None,
            shortcut: None,
            needs_print: false,
            touches_device: false,
            read_only: false,
            has_side_effects: false,
            standalone: false,
            detached: false,
        }
    }

    pub const fn menu(mut self, menu: &'static str) -> Self {
        self.menu = Some(menu);
        self
    }

    pub const fn shortcut(mut self, shortcut: &'static str) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    pub const fn journal(mut self, journal: bool) -> Self {
        self.journal = journal;
        self
    }

    pub const fn undoable(mut self, undoable: bool) -> Self {
        self.undoable = undoable;
        self
    }

    /// Gate the command behind the print permission; see [`CommandMeta::needs_print`].
    pub const fn needs_print(mut self) -> Self {
        self.needs_print = true;
        self
    }

    /// The device command only reads; see [`CommandMeta::read_only`].
    pub const fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// The command writes a file or a library on disk; see [`CommandMeta::has_side_effects`].
    pub const fn side_effects(mut self) -> Self {
        self.has_side_effects = true;
        self
    }

    /// The command never runs inside an atomic batch; see [`CommandMeta::standalone`].
    pub const fn standalone(mut self) -> Self {
        self.standalone = true;
        self
    }

    /// The command blocks on a printer or the print queue; see [`CommandMeta::detached`].
    pub const fn detached(mut self) -> Self {
        self.detached = true;
        self
    }

    /// Whether the command may not run inside an atomic batch: a rollback restores the
    /// session state only, so anything that changes a printer, the print queue, a file or a
    /// library on disk is refused, and so are `standalone` commands. A `read_only` device
    /// command is allowed.
    pub const fn refused_in_atomic(&self) -> bool {
        (self.touches_device && !self.read_only) || self.has_side_effects || self.standalone
    }
}

/// A named, schema-described operation. The only way to change a document.
pub trait Command {
    /// Dotted id, `area.verb[_object]`.
    const ID: &'static str;
    type Params: DeserializeOwned + JsonSchema;
    type Output: Serialize + JsonSchema;

    fn meta() -> CommandMeta;

    /// Whether the command can run now; `Err` is reported as `disabled`.
    fn enabled(_ctx: &Ctx<'_>) -> Result<(), CommandError> {
        Ok(())
    }

    fn run(ctx: &mut Ctx<'_>, p: Self::Params) -> Result<Self::Output, CommandError>;
}

/// Params for commands that take none.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoParams {}

/// Stable error codes (prior-art §4.2 item 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    UnknownCommand,
    BadParams,
    Disabled,
    NoDocument,
    NotFound,
    DeviceUnavailable,
    DeviceError,
    Cancelled,
    /// Refused by the session policy (file roots, print gating).
    Forbidden,
    Internal,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownCommand => "unknown_command",
            Self::BadParams => "bad_params",
            Self::Disabled => "disabled",
            Self::NoDocument => "no_document",
            Self::NotFound => "not_found",
            Self::DeviceUnavailable => "device_unavailable",
            Self::DeviceError => "device_error",
            Self::Cancelled => "cancelled",
            Self::Forbidden => "forbidden",
            Self::Internal => "internal",
        }
    }
}

/// The stable cause of a [`CommandError`] within its [`ErrorCode`]. It tells failures with
/// the same code apart, so no client has to match on the message text (ADR-0004).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// `bad_params`: a library template with that name is already there.
    TemplateExists,
    /// `bad_params`: a template folder with that name is already there.
    FolderExists,
    /// `device_unavailable`: Bluetooth is switched off.
    BluetoothOff,
    /// `device_unavailable`: the app may not use Bluetooth.
    BluetoothPermission,
    /// `device_unavailable`: there is no device at the address.
    NotFound,
}

impl Reason {
    const ALL: [Self; 5] = [
        Self::TemplateExists,
        Self::FolderExists,
        Self::BluetoothOff,
        Self::BluetoothPermission,
        Self::NotFound,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TemplateExists => "template_exists",
            Self::FolderExists => "folder_exists",
            Self::BluetoothOff => "bluetooth_off",
            Self::BluetoothPermission => "bluetooth_permission",
            Self::NotFound => "not_found",
        }
    }
}

/// Read a `reason`, taking one this build does not know as none: a newer peer may send it.
fn known_reason<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Reason>, D::Error> {
    let text = Option::<String>::deserialize(d)?;
    Ok(text.and_then(|t| Reason::ALL.into_iter().find(|r| r.as_str() == t)))
}

/// A command failure; serialised as the envelope's `error` object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, thiserror::Error)]
#[error("{message}")]
pub struct CommandError {
    pub code: ErrorCode,
    pub message: String,
    /// Stable cause within `code`. Set only where a client has to tell two failures with
    /// the same code apart.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_reason"
    )]
    pub reason: Option<Reason>,
    /// Offending param path, e.g. `width_mm` or `props.font_size_pt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    /// Accepted values or nearest valid ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted: Option<Vec<String>>,
    /// What to do next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl CommandError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            reason: None,
            param: None,
            accepted: None,
            hint: None,
        }
    }

    pub fn bad_params(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::BadParams, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message)
    }

    pub fn disabled(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Disabled, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }

    pub fn no_document() -> Self {
        Self::new(ErrorCode::NoDocument, "no document is open")
            .with_hint("run doc.new or doc.open first")
    }

    pub fn with_reason(mut self, reason: Reason) -> Self {
        self.reason = Some(reason);
        self
    }

    pub fn with_param(mut self, param: impl Into<String>) -> Self {
        self.param = Some(param.into());
        self
    }

    pub fn with_accepted<I, S>(mut self, accepted: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.accepted = Some(accepted.into_iter().map(Into::into).collect());
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl From<DeviceError> for CommandError {
    fn from(e: DeviceError) -> Self {
        let message = e.to_string();
        match e {
            DeviceError::NotFound(_)
            | DeviceError::Unavailable(_)
            | DeviceError::UnavailableFor { .. }
            | DeviceError::Disconnected
            | DeviceError::Timeout(_) => {
                let reason = e.reason();
                let e = Self::new(ErrorCode::DeviceUnavailable, message)
                    .with_hint("check the printer is on and in range, then run device.scan");
                match reason {
                    Some(reason) => e.with_reason(reason),
                    None => e,
                }
            }
            DeviceError::Printer { hint, .. } => {
                let e = Self::new(ErrorCode::DeviceError, message);
                if hint.is_empty() {
                    e
                } else {
                    e.with_hint(hint)
                }
            }
            DeviceError::Cancelled => Self::new(ErrorCode::Cancelled, message),
            DeviceError::Other(_) => Self::new(ErrorCode::DeviceError, message),
        }
    }
}

/// Execution context handed to [`Command::run`].
pub struct Ctx<'a> {
    pub(crate) session: &'a mut Session,
    pub(crate) warnings: Vec<String>,
}

impl std::fmt::Debug for Ctx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ctx")
            .field("warnings", &self.warnings)
            .finish_non_exhaustive()
    }
}

impl<'a> Ctx<'a> {
    pub(crate) fn new(session: &'a mut Session) -> Self {
        Self {
            session,
            warnings: Vec::new(),
        }
    }

    pub fn services(&self) -> &Services {
        self.session.services()
    }

    /// Add a warning to the envelope.
    pub fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(message.into());
    }

    /// Resolve an optional `doc_id` param to an open document id (default: active).
    pub fn doc_id(&self, doc_id: Option<&str>) -> Result<String, CommandError> {
        let state = &self.session.state;
        match doc_id {
            Some(id) if state.docs.contains_key(id) => Ok(id.to_owned()),
            Some(id) => Err(CommandError::not_found(format!("no open document `{id}`"))
                .with_param("doc_id")
                .with_accepted(state.docs.keys().cloned())),
            None => state.active.clone().ok_or_else(CommandError::no_document),
        }
    }

    pub fn doc(&self, doc_id: Option<&str>) -> Result<&Document, CommandError> {
        let id = self.doc_id(doc_id)?;
        self.session
            .state
            .docs
            .get(&id)
            .map(|o| &*o.doc)
            .ok_or_else(CommandError::no_document)
    }

    /// Shared handle to the document (cheap clone).
    pub fn doc_arc(&self, doc_id: Option<&str>) -> Result<Arc<Document>, CommandError> {
        let id = self.doc_id(doc_id)?;
        self.session
            .state
            .docs
            .get(&id)
            .map(|o| o.doc.clone())
            .ok_or_else(CommandError::no_document)
    }

    /// Mutable document; copies on write so undo snapshots stay intact.
    pub fn doc_mut(&mut self, doc_id: Option<&str>) -> Result<&mut Document, CommandError> {
        let id = self.doc_id(doc_id)?;
        self.session
            .state
            .docs
            .get_mut(&id)
            .map(|o| Arc::make_mut(&mut o.doc))
            .ok_or_else(CommandError::no_document)
    }

    /// Check `path` against the session's file roots; returns the path to read or write, with
    /// symlinks resolved when the session has roots. Show and store `path` itself.
    pub fn check_path(
        &self,
        param: &str,
        path: &str,
        write: bool,
    ) -> Result<std::path::PathBuf, CommandError> {
        self.session
            .policy()
            .check_path(path, write)
            .map_err(|e| e.with_param(param))
    }

    pub(crate) fn session(&mut self) -> &mut Session {
        self.session
    }
}

/// `not_found` error for an element id, listing known ids.
pub(crate) fn element_not_found(doc: &Document, id: ElementId) -> CommandError {
    CommandError::not_found(format!("no element with id {} in this document", id.0))
        .with_param("id")
        .with_accepted(doc.elements().take(50).map(|e| e.id.0.to_string()))
        .with_hint("run doc.get to list element ids")
}

/// Look up an element or fail with `not_found`.
pub(crate) fn element(doc: &Document, id: ElementId) -> Result<&Element, CommandError> {
    doc.element(id).ok_or_else(|| element_not_found(doc, id))
}

/// Look up an element mutably or fail with `not_found`.
pub(crate) fn element_mut(doc: &mut Document, id: ElementId) -> Result<&mut Element, CommandError> {
    if doc.element(id).is_none() {
        return Err(element_not_found(doc, id));
    }
    doc.element_mut(id)
        .ok_or_else(|| CommandError::internal("element vanished"))
}
