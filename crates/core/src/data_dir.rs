//! Creating Labely's own data directory and the directories below it.

use std::fs::DirBuilder;
use std::io;
use std::path::Path;

/// Create `dir` and its missing parents. `data` is Labely's data directory: `dir` itself or
/// one of its parents. On Unix the directories from `data` down are created for this user
/// only (0700), as they hold documents, the print history and the agent token. Missing
/// parents of `data`, such as `~/.local/share`, are shared with other programs and get the
/// default rights. On Windows everything inherits the rights of its parent.
///
/// The rights of an existing directory stay as they are: the user may have opened it to
/// others on purpose, or pointed `$LABELY_DATA_DIR` at a directory that is not only Labely's.
///
/// Only for Labely's own data, not for folders the user chose.
pub fn create(data: &Path, dir: &Path) -> io::Result<()> {
    // Looks at the parents only when needed: a mobile sandbox may hide those of `data`.
    if !data.is_dir()
        && let Some(parent) = data.parent()
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_every_level_and_accepts_existing_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("share/labely");
        let dir = data.join("templates/Shop");
        create(&data, &dir).unwrap();
        create(&data, &dir).unwrap();
        create(&data, &data).unwrap();
        assert!(dir.is_dir());
        // The parent of a bare file name.
        create(Path::new(""), Path::new("")).unwrap();

        let file = tmp.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(create(&file, &file).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn only_new_directories_of_our_own_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let tmp = tempfile::tempdir().unwrap();
        let plain = tmp.path().join("plain");
        std::fs::create_dir(&plain).unwrap();

        let share = tmp.path().join("local/share");
        let data = share.join("labely");
        create(&data, &data.join("templates/Shop")).unwrap();
        for ours in ["", "templates", "templates/Shop"] {
            assert_eq!(mode(&data.join(ours)), 0o700, "{ours}");
        }
        for other in [&share, &tmp.path().join("local")] {
            assert_eq!(mode(other), mode(&plain), "{}", other.display());
        }

        std::fs::set_permissions(&data, PermissionsExt::from_mode(0o755)).unwrap();
        create(&data, &data.join("history")).unwrap();
        assert_eq!(mode(&data), 0o755);
        assert_eq!(mode(&data.join("history")), 0o700);
    }
}
