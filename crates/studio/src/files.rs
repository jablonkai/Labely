//! File picking behind a trait: the studio asks a [`FilePicker`] for paths, so tests can
//! answer in place of the native dialogs.

use std::path::PathBuf;
use std::sync::Arc;

use crate::app::LabelyApp;

/// Where the studio asks the user for a file. `None` means the user cancelled.
pub trait FilePicker: std::fmt::Debug + Send + Sync {
    /// One file to open, with one of the extensions `exts`.
    fn open(&self, exts: &[&str]) -> Option<PathBuf>;
    /// Several files to open.
    fn open_many(&self, exts: &[&str]) -> Option<Vec<PathBuf>>;
    /// A file to write: `filter` names the extensions `exts`, `file_name` is the suggestion.
    fn save(&self, filter: &str, exts: &[&str], file_name: &str) -> Option<PathBuf>;
    /// A folder; a picker without folder support returns `None`.
    fn folder(&self) -> Option<PathBuf> {
        None
    }
}

/// The operating system's file dialogs.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeDialogs;

impl FilePicker for NativeDialogs {
    fn open(&self, exts: &[&str]) -> Option<PathBuf> {
        rfd::FileDialog::new().add_filter("", exts).pick_file()
    }

    fn open_many(&self, exts: &[&str]) -> Option<Vec<PathBuf>> {
        rfd::FileDialog::new().add_filter("", exts).pick_files()
    }

    fn save(&self, filter: &str, exts: &[&str], file_name: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter(filter, exts)
            .set_file_name(file_name)
            .save_file()
    }

    fn folder(&self) -> Option<PathBuf> {
        rfd::FileDialog::new().pick_folder()
    }
}

/// The picker to ask: `StudioOptions::file_picker`, else the native dialogs. Without either
/// (`native_dialogs` off), says so in the status bar and returns `None`.
pub fn picker(app: &mut LabelyApp) -> Option<Arc<dyn FilePicker>> {
    if let Some(picker) = &app.opts.file_picker {
        return Some(Arc::clone(picker));
    }
    if app.opts.native_dialogs {
        return Some(Arc::new(NativeDialogs));
    }
    app.set_status(app.i18n.t("status-no-dialogs"), true);
    None
}
