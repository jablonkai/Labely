//! Session policy: what a frontend lets commands do (ADR-0005 safety rules).
//!
//! The CLI runs unrestricted. The MCP server restricts file access to configured roots and
//! refuses `print.*` until the user allows agent printing.

use std::path::{Component, Path, PathBuf};

use crate::command::{CommandError, ErrorCode};

/// Limits applied by [`Session::execute`](crate::Session::execute) and file commands.
#[derive(Debug, Clone)]
pub struct Policy {
    /// Directories file commands may read and write below; `None` means anywhere.
    pub file_roots: Option<Vec<PathBuf>>,
    /// With `file_roots`: refuse hidden files and directories below a root. A root may itself
    /// be hidden or lie below a hidden directory.
    pub refuse_hidden: bool,
    /// With `file_roots`: files and directories that are refused even below a root.
    pub denied: Vec<PathBuf>,
    /// Whether `print.*` commands may run.
    pub allow_print: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self::unrestricted()
    }
}

impl Policy {
    pub fn unrestricted() -> Self {
        Self {
            file_roots: None,
            refuse_hidden: false,
            denied: Vec::new(),
            allow_print: true,
        }
    }

    /// No file access outside `roots`, printing off.
    pub fn restricted(roots: Vec<PathBuf>) -> Self {
        Self {
            file_roots: Some(
                roots
                    .iter()
                    .filter_map(|r| resolve(r, false).ok())
                    .collect(),
            ),
            refuse_hidden: false,
            denied: Vec::new(),
            allow_print: false,
        }
    }

    /// [`restricted`](Self::restricted) for an agent: hidden files and directories below the
    /// roots are refused, and so is `app_data`, Labely's own files, whatever the roots are.
    pub fn agent(roots: Vec<PathBuf>, app_data: Vec<PathBuf>) -> Self {
        Self {
            refuse_hidden: true,
            denied: app_data,
            ..Self::restricted(roots)
        }
    }

    /// Resolve `path` and check it lies under a root. `write` paths need not exist yet.
    ///
    /// Read or write the returned path, not `path`: it has the symlinks resolved. Show and
    /// store `path`, as the resolved form can look foreign (`/private/var/…`, `\\?\C:\…`).
    pub fn check_path(&self, path: &str, write: bool) -> Result<PathBuf, CommandError> {
        let p = PathBuf::from(path);
        let Some(roots) = &self.file_roots else {
            return Ok(p);
        };
        let Ok(resolved) = resolve(&p, write) else {
            return Err(CommandError::new(
                ErrorCode::Forbidden,
                format!("`{path}` goes through a symbolic link whose target does not exist"),
            )
            .with_hint("write to a path without the broken link"));
        };
        // Resolved here, not in the constructor: the directory may have been created since.
        if self
            .denied
            .iter()
            .filter_map(|d| resolve(d, false).ok())
            .any(|d| resolved.starts_with(d))
        {
            return Err(CommandError::new(
                ErrorCode::Forbidden,
                format!("`{path}` is in Labely's own data directory"),
            )
            .with_hint("use the template.*, paper.* and job.history* commands instead"));
        }
        let mut hidden = false;
        for root in roots {
            let Ok(below) = resolved.strip_prefix(root) else {
                continue;
            };
            if !self.refuse_hidden || !has_hidden(root, below) {
                return Ok(resolved);
            }
            hidden = true;
        }
        let e = if hidden {
            CommandError::new(
                ErrorCode::Forbidden,
                format!("`{path}` is hidden or in a hidden directory"),
            )
            .with_hint("use a path without hidden files and directories")
        } else {
            CommandError::new(
                ErrorCode::Forbidden,
                format!("`{path}` is outside the allowed file roots"),
            )
            .with_hint("use a path below one of the accepted roots")
        };
        Err(e.with_accepted(roots.iter().map(|r| r.display().to_string())))
    }

    /// `forbidden` unless printing is allowed.
    pub fn check_print(&self, id: &str) -> Result<(), CommandError> {
        if self.allow_print {
            Ok(())
        } else {
            Err(CommandError::new(
                ErrorCode::Forbidden,
                format!("`{id}` is not allowed: agent printing is off"),
            )
            .with_hint(
                "ask the user to allow agent printing in the studio, or start `labely mcp \
                 --headless --allow-print`; render_preview and check still work",
            ))
        }
    }
}

/// Whether a component of `below`, a path relative to `root`, is hidden: by a leading dot, or
/// by the file system's own flag.
fn has_hidden(root: &Path, below: &Path) -> bool {
    let mut at = root.to_path_buf();
    below.components().any(|c| {
        at.push(c);
        c.as_os_str().as_encoded_bytes().starts_with(b".")
            || std::fs::symlink_metadata(&at).is_ok_and(|m| flagged_hidden(&m))
    })
}

/// `FILE_ATTRIBUTE_HIDDEN`, e.g. `AppData`.
#[cfg(windows)]
fn flagged_hidden(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x2 != 0
}

/// `UF_HIDDEN`, e.g. `~/Library`.
#[cfg(target_os = "macos")]
fn flagged_hidden(m: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    m.st_flags() & 0x8000 != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
fn flagged_hidden(_: &std::fs::Metadata) -> bool {
    false
}

/// `path` ends at, or goes through, a symlink whose target does not exist.
#[derive(Debug)]
struct Dangling;

/// Absolute, `..`-free path with the symlinks of its existing part resolved. Components that
/// do not exist are kept by name. With `write`, a dangling symlink is an error: writing
/// would create its target.
fn resolve(p: &Path, write: bool) -> Result<PathBuf, Dangling> {
    // `absolute` also applies the Windows rules for `..`, trailing dots and device names.
    // It refuses only the empty path, which means the current directory here.
    let abs = std::path::absolute(p)
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default().join(p));
    if let Ok(c) = abs.canonicalize() {
        return Ok(c);
    }
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            // `C:` alone means the current directory of that drive: wait for the root.
            Component::Prefix(_) => out.push(c),
            other => {
                out.push(other);
                if let Ok(c) = out.canonicalize() {
                    out = c;
                } else if write && out.is_symlink() {
                    return Err(Dangling);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots() {
        let dir = std::env::temp_dir().join(format!("labely-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = Policy::restricted(vec![dir.clone()]);
        let inside = dir.join("a.labely");
        assert!(p.check_path(inside.to_str().unwrap(), true).is_ok());
        let escape = dir.join("../x.labely");
        let e = p.check_path(escape.to_str().unwrap(), true).unwrap_err();
        assert_eq!(e.code, ErrorCode::Forbidden);
        assert!(p.check_path("/etc/passwd", false).is_err());
        assert!(
            Policy::unrestricted()
                .check_path("/etc/passwd", false)
                .is_ok()
        );
        assert!(p.check_print("print.submit").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_directories_stay_below_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let p = Policy::restricted(vec![dir.path().to_path_buf()]);
        let check = |rel: &str| p.check_path(dir.path().join(rel).to_str().unwrap(), true);
        assert_eq!(
            check("a/b/c.png").unwrap(),
            root.join("a").join("b").join("c.png")
        );
        assert_eq!(check("a/../c.png").unwrap(), root.join("c.png"));
        assert!(check("a/../../c.png").is_err());

        // A root that does not exist yet.
        let p = Policy::restricted(vec![dir.path().join("later")]);
        let inside = dir.path().join("later").join("x.png");
        assert!(p.check_path(inside.to_str().unwrap(), true).is_ok());
        assert!(check("later/x.png").is_ok());
    }

    #[test]
    fn agents_get_no_hidden_files_and_no_app_data() {
        let dir = tempfile::tempdir().unwrap();
        // The root itself lies below a hidden directory.
        let root = dir.path().canonicalize().unwrap().join(".lane/labels");
        let data = root.join("Labely");
        std::fs::create_dir_all(root.join(".ssh")).unwrap();
        let p = Policy::agent(vec![root.clone()], vec![data.clone()]);
        // Created after the policy.
        std::fs::create_dir_all(&data).unwrap();
        let check = |rel: &str, write| p.check_path(root.join(rel).to_str().unwrap(), write);
        for rel in [
            ".ssh/id_rsa",
            ".ssh",
            ".zshrc",
            "new/.aws/credentials",
            "sub/../.ssh/id_rsa",
            "Labely/mcp-connection.json",
            "Labely",
            "sub/../Labely/recovery/x.labely",
        ] {
            for write in [false, true] {
                let e = check(rel, write).unwrap_err();
                assert_eq!(e.code, ErrorCode::Forbidden, "{rel}");
            }
        }
        for rel in ["a.labely", "sub/b.png", "Labely 2/c.png", "dots.in.name"] {
            assert!(check(rel, true).is_ok(), "{rel}");
        }
        // The app-data directory stays closed as a root of its own; a hidden one opens.
        let p = Policy::agent(vec![data.clone(), root.join(".ssh")], vec![data.clone()]);
        let check = |rel: &str| p.check_path(root.join(rel).to_str().unwrap(), true);
        assert!(check("Labely/studio.json").is_err());
        assert!(check(".ssh/x").is_ok());
        // Only agents are limited.
        let p = Policy::restricted(vec![root.clone()]);
        assert!(
            p.check_path(root.join(".ssh/x").to_str().unwrap(), true)
                .is_ok()
        );
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_lead_agents_to_hidden_files_or_app_data() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for d in [".ssh", "data"] {
            std::fs::create_dir(root.join(d)).unwrap();
            std::fs::write(root.join(d).join("secret"), "x").unwrap();
        }
        symlink(root.join(".ssh"), root.join("keys")).unwrap();
        symlink(root.join("data/secret"), root.join("a.csv")).unwrap();
        symlink(root.join("data"), root.join("data-link")).unwrap();
        // The app-data directory is given through a link as well.
        let p = Policy::agent(vec![root.clone()], vec![root.join("data-link")]);
        for rel in [
            "keys/secret",
            "keys/new",
            "a.csv",
            "data/secret",
            "data/new",
        ] {
            for write in [false, true] {
                assert!(
                    p.check_path(root.join(rel).to_str().unwrap(), write)
                        .is_err(),
                    "{rel}"
                );
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_file_system_hides_files_too() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let lib = root.join("Library");
        std::fs::create_dir(&lib).unwrap();
        let p = Policy::agent(vec![root], Vec::new());
        let file = lib.join("x.csv");
        assert!(p.check_path(file.to_str().unwrap(), true).is_ok());
        let ok = std::process::Command::new("chflags")
            .arg("hidden")
            .arg(&lib)
            .status()
            .unwrap();
        assert!(ok.success());
        assert!(p.check_path(file.to_str().unwrap(), true).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_do_not_lead_out_of_the_root() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        symlink(outside.path(), root.join("out")).unwrap();
        symlink(outside.path().join("new.png"), root.join("dangling")).unwrap();
        symlink(root.join("real"), root.join("in")).unwrap();
        let p = Policy::restricted(vec![root.clone()]);
        let check = |rel: &str, write| p.check_path(root.join(rel).to_str().unwrap(), write);
        for rel in [
            "out/x.png",
            "out/sub/dir",
            "missing/../out/sub/dir",
            "dangling",
            "dangling/sub",
        ] {
            let e = check(rel, true).unwrap_err();
            assert_eq!(e.code, ErrorCode::Forbidden, "{rel}");
        }
        assert!(check("out/sub/dir", false).is_err());
        // A link that stays inside is followed, and the real path comes back.
        assert_eq!(
            check("in/sub/x.png", true).unwrap(),
            root.join("real/sub/x.png")
        );
    }
}
