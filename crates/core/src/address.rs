//! Printer address helpers shared by the commands and the device hub.

/// Split the target of an address (after `scheme:`) from its `?key=value` options.
///
/// The options follow the last `?` that has no path separator after it. A Windows
/// verbatim path such as `\\?\C:\out` therefore stays whole, with or without options.
pub fn split_query(rest: &str) -> (&str, Option<&str>) {
    match rest.rsplit_once('?') {
        Some((target, query)) if !query.contains(['/', '\\']) => (target, Some(query)),
        _ => (rest, None),
    }
}

/// Directory a `fake:` printer writes to, from the address after the scheme. Without one it
/// is `labely-fake-out` in the current directory.
pub fn fake_dir(rest: &str) -> &str {
    match split_query(rest).0 {
        "" => "labely-fake-out",
        dir => dir,
    }
}

/// `address` with `?model=<model>` added, for the schemes whose printer does not say what it
/// is: `usb:`, `tcp:` and `ble:`. An empty model, another scheme or an address that already
/// names a model gives the address back unchanged.
pub fn with_model(address: &str, model: &str) -> String {
    let takes_model = ["usb:", "tcp:", "ble:"]
        .iter()
        .any(|scheme| address.starts_with(scheme));
    if model.is_empty() || !takes_model {
        return address.to_owned();
    }
    match split_query(address).1 {
        Some(query) if query.split('&').any(|o| o.starts_with("model=")) => address.to_owned(),
        Some(_) => format!("{address}&model={model}"),
        None => format!("{address}?model={model}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{fake_dir, split_query, with_model};

    #[test]
    fn adds_a_model_where_the_address_takes_one() {
        assert_eq!(
            with_model("tcp:192.168.1.50", "generic.zpl_203"),
            "tcp:192.168.1.50?model=generic.zpl_203"
        );
        assert_eq!(
            with_model("usb:/dev/cu.usbmodem1", "generic.tspl_203"),
            "usb:/dev/cu.usbmodem1?model=generic.tspl_203"
        );
        // Nothing picked, a model already there, or a scheme with its own form.
        assert_eq!(with_model("tcp:[fe80::1]:9100", ""), "tcp:[fe80::1]:9100");
        assert_eq!(
            with_model("usb:COM3?model=a.b", "c.d"),
            "usb:COM3?model=a.b"
        );
        assert_eq!(with_model("sim:niimbot.d110", "c.d"), "sim:niimbot.d110");
    }

    #[test]
    fn splits_options() {
        assert_eq!(
            split_query("/tmp/out?model=x"),
            ("/tmp/out", Some("model=x"))
        );
        assert_eq!(split_query("/tmp/out"), ("/tmp/out", None));
        assert_eq!(split_query("?model=x"), ("", Some("model=x")));
    }

    #[test]
    fn a_fake_printer_has_a_default_directory() {
        assert_eq!(fake_dir(""), "labely-fake-out");
        assert_eq!(fake_dir("?model=x"), "labely-fake-out");
        assert_eq!(fake_dir("/tmp/out?model=x"), "/tmp/out");
    }

    #[test]
    fn keeps_windows_verbatim_paths() {
        assert_eq!(split_query(r"\\?\C:\out"), (r"\\?\C:\out", None));
        assert_eq!(
            split_query(r"\\?\C:\out?model=x&delay_ms=5"),
            (r"\\?\C:\out", Some("model=x&delay_ms=5"))
        );
    }
}
