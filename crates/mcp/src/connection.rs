//! `<app-data>/mcp-connection.json`: where the studio's MCP server listens and its token.
//!
//! Written by the studio (mode 0600 on Unix) while its server runs, read by `labely mcp`
//! to bridge, and removed on shutdown.

use std::ffi::OsString;
use std::hash::{BuildHasher, RandomState};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::McpError;

/// Default studio MCP port.
pub const DEFAULT_PORT: u16 = 7878;

/// Contents of the connection file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionInfo {
    /// e.g. `http://127.0.0.1:7878/mcp`
    pub url: String,
    /// Bearer token (without `Bearer `).
    pub token: String,
    /// Process id of the studio.
    pub pid: u32,
}

/// Per-user data directory: `$LABELY_DATA_DIR`, else the platform default.
///
/// Without a home directory it is a new directory in the system's temp directory that only
/// this user can open, the same one for the whole process. Nothing in it is found again by
/// the next run, which is logged as an error.
pub fn data_dir() -> PathBuf {
    static NO_HOME: OnceLock<PathBuf> = OnceLock::new();
    // `home_dir` asks the user database when the environment has no home directory.
    resolve_data_dir(|name| std::env::var_os(name), std::env::home_dir()).unwrap_or_else(|| {
        NO_HOME
            .get_or_init(|| {
                let dir = private_dir(&std::env::temp_dir());
                tracing::error!(
                    "no home directory: data goes to {} for this run only; set LABELY_DATA_DIR to keep it",
                    dir.display()
                );
                dir
            })
            .clone()
    })
}

/// The data directory named by the environment `var` and `home`. Empty and relative values
/// are skipped, since they would put the data into the current directory; only
/// `$LABELY_DATA_DIR` may be relative.
fn resolve_data_dir(
    var: impl Fn(&str) -> Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(d) = var("LABELY_DATA_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    let absolute = |p: &PathBuf| p.is_absolute();
    let dir_var = |name| var(name).map(PathBuf::from).filter(absolute);
    let home = home.filter(absolute);
    if cfg!(target_os = "macos") {
        Some(home?.join("Library/Application Support/Labely"))
    } else if cfg!(windows) {
        Some(dir_var("APPDATA").or(home)?.join("Labely"))
    } else {
        let data = dir_var("XDG_DATA_HOME").or_else(|| Some(home?.join(".local/share")))?;
        Some(data.join("labely"))
    }
}

/// Create a directory in `parent` that only this user can open. When that fails, the
/// returned path does not exist and its name is not guessable, so nobody can prepare it.
fn private_dir(parent: &Path) -> PathBuf {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    let mut dir = parent.join(format!("labely-{}", random_name()));
    for _ in 0..ATTEMPTS {
        // Not recursive: an existing directory or link is an error, never reused.
        match builder.create(&dir) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                dir = parent.join(format!("labely-{}", random_name()));
            }
            _ => break,
        }
    }
    dir
}

/// How many random names to try before giving up.
const ATTEMPTS: usize = 8;

/// A name other users cannot guess. The safety comes from creating the file or directory
/// exclusively; the name only keeps others from blocking it.
fn random_name() -> String {
    // Every `RandomState` has its own keys, seeded by the system.
    format!("{:016x}", RandomState::new().hash_one(std::process::id()))
}

/// Default connection file path.
pub fn default_path() -> PathBuf {
    data_dir().join("mcp-connection.json")
}

/// 32 random bytes as hex.
pub fn new_token() -> Result<String, McpError> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| McpError::Connection(format!("no randomness: {e}")))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Write `info` to `path`, readable by the owner only. Directories it has to create are
/// private to the owner as well.
pub fn write(path: &Path, info: &ConnectionInfo) -> Result<(), McpError> {
    if let Some(dir) = path.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
    }
    let json = serde_json::to_vec_pretty(info).map_err(|e| McpError::Connection(e.to_string()))?;
    let names = (0..ATTEMPTS).map(|_| path.with_extension(format!("json.{}.tmp", random_name())));
    Ok(replace(path, &json, names)?)
}

/// Write `data` to the first of `temps` that does not exist yet and rename it to `path`.
fn replace(
    path: &Path,
    data: &[u8],
    temps: impl IntoIterator<Item = PathBuf>,
) -> std::io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    // `create_new` neither follows a link nor opens a file somebody else made, whose mode
    // would stay as it was.
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    for tmp in temps {
        let mut file = match opts.open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let written = file.write_all(data);
        // Windows does not rename an open file.
        drop(file);
        return written
            .and_then(|()| std::fs::rename(&tmp, path))
            .inspect_err(|_| {
                std::fs::remove_file(&tmp).ok();
            });
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Read the connection file; `Ok(None)` when it does not exist.
pub fn read(path: &Path) -> Result<Option<ConnectionInfo>, McpError> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| McpError::Connection(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Remove the file if it still belongs to this process.
pub fn remove_own(path: &Path) {
    if let Ok(Some(info)) = read(path)
        && info.pid == std::process::id()
    {
        std::fs::remove_file(path).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> ConnectionInfo {
        ConnectionInfo {
            url: "http://127.0.0.1:1/mcp".into(),
            token: new_token().unwrap(),
            pid: std::process::id(),
        }
    }

    fn names(dir: &Path) -> Vec<OsString> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::symlink_metadata(path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    }

    #[test]
    fn roundtrip_and_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/c.json");
        let first = info();
        assert_eq!(first.token.len(), 64);
        write(&path, &first).unwrap();
        assert_eq!(read(&path).unwrap(), Some(first));
        // Replaces the file of an earlier run.
        let second = info();
        write(&path, &second).unwrap();
        assert_eq!(read(&path).unwrap(), Some(second));
        assert_eq!(names(path.parent().unwrap()), ["c.json"]);
        #[cfg(unix)]
        {
            assert_eq!(mode(&path), 0o600);
            assert_eq!(mode(path.parent().unwrap()), 0o700);
        }
        remove_own(&path);
        assert_eq!(read(&path).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_planted_fixed_temp_file_is_not_used() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        let planted = dir.path().join("c.json.tmp");
        std::fs::write(&planted, "planted").unwrap();
        std::fs::set_permissions(&planted, std::fs::Permissions::from_mode(0o666)).unwrap();
        write(&path, &info()).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(std::fs::read(&planted).unwrap(), b"planted");
    }

    #[test]
    fn a_taken_temp_name_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("leftover"), "old").unwrap();
        let mut taken = vec![at("leftover")];
        #[cfg(unix)]
        {
            std::fs::write(at("victim"), "victim").unwrap();
            std::os::unix::fs::symlink(at("victim"), at("link")).unwrap();
            std::os::unix::fs::symlink(at("nowhere"), at("dangling")).unwrap();
            taken.extend([at("link"), at("dangling")]);
        }
        let before = names(dir.path());

        let err = replace(&at("c.json"), b"new", taken.clone()).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(names(dir.path()), before);

        taken.push(at("free"));
        replace(&at("c.json"), b"new", taken).unwrap();
        assert_eq!(std::fs::read(at("c.json")).unwrap(), b"new");
        assert_eq!(std::fs::read(at("leftover")).unwrap(), b"old");
        assert!(!at("free").exists());
        #[cfg(unix)]
        {
            assert_eq!(std::fs::read(at("victim")).unwrap(), b"victim");
            assert!(!at("nowhere").exists());
            assert!(at("link").is_symlink() && at("dangling").is_symlink());
        }
    }

    #[test]
    fn a_failed_write_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        // A file cannot replace a directory.
        let path = dir.path().join("c.json");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("x"), "").unwrap();
        assert!(write(&path, &info()).is_err());
        assert_eq!(names(dir.path()), ["c.json"]);
    }

    #[test]
    fn data_dir_needs_an_absolute_home() {
        let none = |_: &str| None;
        let empty = |_: &str| Some(OsString::new());
        let relative = |name: &str| (name != "LABELY_DATA_DIR").then(|| OsString::from("rel"));
        let home = std::env::temp_dir();
        let default = resolve_data_dir(none, Some(home.clone())).unwrap();
        assert!(default.starts_with(&home) && default != home);
        assert_eq!(
            resolve_data_dir(empty, Some(home.clone())),
            Some(default.clone())
        );
        assert_eq!(
            resolve_data_dir(relative, Some(home.clone())),
            Some(default)
        );
        for home in [None, Some(PathBuf::new()), Some(PathBuf::from("rel"))] {
            assert_eq!(resolve_data_dir(none, home.clone()), None);
            assert_eq!(resolve_data_dir(empty, home.clone()), None);
            assert_eq!(resolve_data_dir(relative, home), None);
        }
        let chosen = |name: &str| (name == "LABELY_DATA_DIR").then(|| OsString::from("mine"));
        assert_eq!(resolve_data_dir(chosen, None), Some(PathBuf::from("mine")));
    }

    #[test]
    fn the_directory_without_a_home_is_new_and_private() {
        let parent = tempfile::tempdir().unwrap();
        let (a, b) = (private_dir(parent.path()), private_dir(parent.path()));
        assert_ne!(a, b);
        assert!(a.is_dir() && b.is_dir());
        #[cfg(unix)]
        assert_eq!(mode(&a), 0o700);
    }
}
