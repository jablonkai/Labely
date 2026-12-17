//! The folders agents may read and write (ADR-0012): `--agent-root`, else the user's choice in
//! Settings, else `Documents/Labely`. Only the user changes them; no command does.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use labely_core::Policy;

use crate::app::{LabelyApp, StudioOptions};
use crate::prefs::Prefs;

/// The allowed folders, shared with the `POST /print` jobs.
#[derive(Debug, Clone)]
pub struct AgentFolders {
    list: Arc<Mutex<Vec<PathBuf>>>,
    /// Created when an agent first needs it.
    default: Option<PathBuf>,
    /// Labely's own files, refused whatever the folders are.
    app_data: Vec<PathBuf>,
    /// Given with `--agent-root`: the settings only show them.
    fixed: bool,
}

impl AgentFolders {
    pub fn new(opts: &StudioOptions, prefs: &Prefs) -> Self {
        let default = opts.agent_default_folder.clone().or_else(default_folder);
        let fixed = !opts.agent_roots.is_empty();
        let list = if fixed {
            opts.agent_roots.clone()
        } else {
            prefs
                .agent_folders
                .clone()
                .unwrap_or_else(|| default.iter().cloned().collect())
        };
        let mut app_data = vec![labely_mcp::connection::data_dir()];
        app_data.extend(
            [
                &opts.connection_file,
                &opts.template_dir,
                &opts.history_dir,
                &opts.paper_file,
                &opts.prefs_file,
                &opts.recovery_dir,
            ]
            .into_iter()
            .flatten()
            .cloned(),
        );
        Self {
            list: Arc::new(Mutex::new(list)),
            default,
            app_data,
            fixed,
        }
    }

    pub fn list(&self) -> Vec<PathBuf> {
        self.list
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The folders come from `--agent-root` and cannot be changed in this run.
    pub fn fixed(&self) -> bool {
        self.fixed
    }

    fn set(&self, list: Vec<PathBuf>) {
        *self.list.lock().unwrap_or_else(PoisonError::into_inner) = list;
    }

    /// The policy of an agent call made now, with printing off. Creates the default folder
    /// when it is allowed and missing: not at start, as macOS asks the user before an app
    /// may use `Documents`.
    pub fn policy(&self) -> Policy {
        let list = self.list();
        if let Some(dir) = &self.default
            && list.contains(dir)
            && let Err(e) = std::fs::create_dir_all(dir)
        {
            tracing::warn!("cannot create {}: {e}", dir.display());
        }
        Policy::agent(list, self.app_data.clone())
    }
}

/// `Documents/Labely` in the user's home directory.
fn default_folder() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| home.join("Documents").join("Labely"))
}

impl LabelyApp {
    /// Let agents use `folder` as well, also in later runs.
    pub fn add_agent_folder(&mut self, folder: PathBuf) {
        let mut list = self.agent_folders.list();
        if !list.contains(&folder) {
            list.push(folder);
            self.set_agent_folders(list);
        }
    }

    /// Stop agents from using `folder`, also in later runs.
    pub fn remove_agent_folder(&mut self, folder: &Path) {
        let mut list = self.agent_folders.list();
        list.retain(|f| f != folder);
        self.set_agent_folders(list);
    }

    fn set_agent_folders(&mut self, list: Vec<PathBuf>) {
        if self.agent_folders.fixed() {
            return;
        }
        self.agent_folders.set(list.clone());
        self.prefs.agent_folders = Some(list);
        self.save_prefs();
    }
}
