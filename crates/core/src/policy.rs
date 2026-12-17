//! Session policy: what a frontend lets commands do (ADR-0005 safety rules).
//!
//! The CLI runs unrestricted. The MCP server restricts file access to configured roots and
//! refuses `print.*` until the user allows agent printing.

use std::path::{Component, Path, PathBuf};

use crate::address::{fake_dir, split_query};
use crate::command::{CommandError, ErrorCode};
use crate::services::DeviceHub;

/// Limits applied by [`Session::execute`](crate::Session::execute) and file commands.
#[derive(Debug, Clone)]
pub struct Policy {
    /// Directories file commands may read and write below; `None` means anywhere.
    pub file_roots: Option<Vec<PathBuf>>,
    /// Whether `print.*` commands may run, and `device.connect` may open any address
    /// (see [`Policy::check_connect`]).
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
            allow_print: false,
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
        if roots.iter().any(|r| resolved.starts_with(r)) {
            return Ok(resolved);
        }
        Err(CommandError::new(
            ErrorCode::Forbidden,
            format!("`{path}` is outside the allowed file roots"),
        )
        .with_accepted(roots.iter().map(|r| r.display().to_string()))
        .with_hint("use a path below one of the accepted roots"))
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

    /// Check that `device.connect` may open `address`, before anything is opened.
    ///
    /// A `fake:` printer writes files, so its directory follows the file roots. Without print
    /// permission the other addresses must be ones that Labely finds itself (`ble:`, `sim:`, a
    /// USB serial port that is plugged in) or already connected, so an agent cannot reach an
    /// arbitrary network endpoint or device file. A scheme added later is refused until it is
    /// listed here.
    pub fn check_connect(
        &self,
        address: &str,
        devices: &dyn DeviceHub,
    ) -> Result<(), CommandError> {
        let (scheme, target) = address.split_once(':').unwrap_or((address, ""));
        let scheme = scheme.trim().to_ascii_lowercase();
        if scheme == "fake" {
            return self.check_path(fake_dir(target), true).map(|_| ());
        }
        if self.allow_print
            || matches!(scheme.as_str(), "ble" | "sim")
            || devices.connected().iter().any(|d| d.address == address)
        {
            return Ok(());
        }
        let mut e = CommandError::new(
            ErrorCode::Forbidden,
            format!("connecting to `{address}` is not allowed while agent printing is off"),
        )
        .with_hint(
            "connect to a printer that device.scan finds, or ask the user to connect to this \
             one or to allow agent printing",
        );
        if scheme == "usb" {
            // Compared as the hub opens it, so a spelling that differs is refused.
            let port = split_query(target).0;
            let ports = devices.usb_ports();
            if ports
                .iter()
                .any(|d| d.address.strip_prefix("usb:") == Some(port))
            {
                return Ok(());
            }
            if !ports.is_empty() {
                e = e.with_accepted(ports.into_iter().map(|d| d.address));
            }
        }
        Err(e)
    }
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
    use crate::services::{DeviceError, DeviceInfo};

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

    /// A hub with one USB port and one connected network printer; it opens nothing.
    struct Ports;

    impl DeviceHub for Ports {
        fn models(&self) -> Vec<crate::services::ModelInfo> {
            Vec::new()
        }
        fn scan(&self, _: u64) -> Result<Vec<DeviceInfo>, DeviceError> {
            Err(DeviceError::Other("not used".into()))
        }
        fn usb_ports(&self) -> Vec<DeviceInfo> {
            vec![device("usb:/dev/cu.usbmodem1")]
        }
        fn connected(&self) -> Vec<DeviceInfo> {
            vec![device("tcp:10.0.0.5?model=generic.zpl_203")]
        }
        fn connect(&self, _: &str) -> Result<DeviceInfo, DeviceError> {
            Err(DeviceError::Other("not used".into()))
        }
        fn disconnect(&self, _: &str) -> Result<(), DeviceError> {
            Err(DeviceError::Other("not used".into()))
        }
        fn status(&self, _: &str) -> Result<crate::services::DeviceStatus, DeviceError> {
            Err(DeviceError::Other("not used".into()))
        }
        fn print(
            &self,
            _: &str,
            _: crate::services::PrintRequest,
            _: &crate::services::JobControl,
        ) -> Result<crate::services::PrintReport, DeviceError> {
            Err(DeviceError::Other("not used".into()))
        }
    }

    fn device(address: &str) -> DeviceInfo {
        DeviceInfo {
            address: address.to_owned(),
            name: String::new(),
            connected: false,
            model: None,
            firmware: None,
            hardware: None,
            serial: None,
        }
    }

    #[test]
    fn connecting_without_print_permission_is_limited_to_found_printers() {
        let mut p = Policy::restricted(Vec::new());
        for address in [
            "ble:AA:BB",
            "ble:AA:BB?model=phomemo.m110",
            "sim:",
            "usb:/dev/cu.usbmodem1",
            "usb:/dev/cu.usbmodem1?model=generic.tspl_203",
            "tcp:10.0.0.5?model=generic.zpl_203",
        ] {
            assert!(p.check_connect(address, &Ports).is_ok(), "{address}");
        }
        let refused = [
            "tcp:10.0.0.5",
            "Tcp:10.0.0.6:22",
            " tcp:10.0.0.6",
            "usb:/dev/cu.usbmodem2",
            "usb: /dev/cu.usbmodem1",
            "usb:/dev/cu.usbmodem1/../disk0",
            "usb:/dev/cu.usbmodem1?model=x/../../disk0",
            "lpr:printer",
            "",
        ];
        for address in refused {
            let e = p.check_connect(address, &Ports).unwrap_err();
            assert_eq!(e.code, ErrorCode::Forbidden, "{address}");
            assert!(e.hint.is_some(), "{address}");
        }
        let e = p.check_connect("usb:/dev/null", &Ports).unwrap_err();
        assert_eq!(e.accepted.unwrap(), ["usb:/dev/cu.usbmodem1"]);

        p.allow_print = true;
        for address in refused {
            assert!(p.check_connect(address, &Ports).is_ok(), "{address}");
        }
        // The file roots hold with the print permission too.
        assert!(p.check_connect("fake:/", &Ports).is_err());
        assert!(
            Policy::unrestricted()
                .check_connect("fake:/", &Ports)
                .is_ok()
        );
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
