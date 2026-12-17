//! Size-bounded reads of files and base64 params.

use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

#[derive(Debug)]
pub(crate) enum ReadError {
    Io(io::Error),
    TooLarge,
}

impl From<io::Error> for ReadError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Read the regular file at `path`, holding at most `max` + 1 bytes of it. Anything else is
/// refused, if possible before it is opened: that alone can have an effect on a device.
pub(crate) fn read_bounded(path: &Path, max: usize) -> Result<Vec<u8>, ReadError> {
    require_regular(&std::fs::metadata(path)?)?;
    let file = open_regular(path)?;
    if file.metadata()?.len() > max as u64 {
        return Err(ReadError::TooLarge);
    }
    // The file may still grow, and some report no length.
    read_at_most(file, max)
}

fn require_regular(meta: &Metadata) -> io::Result<()> {
    if meta.is_file() {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "not a regular file",
    ))
}

/// Open `path` and check what was opened, which a file swapped in meanwhile cannot change.
fn open_regular(path: &Path) -> io::Result<File> {
    let file = open_nonblocking(path)?;
    require_regular(&file.metadata()?)?;
    Ok(file)
}

/// Opening a pipe nobody writes to would otherwise never return. Reads of a regular file are
/// the same in this mode.
#[cfg(unix)]
fn open_nonblocking(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut opts = File::options();
    opts.read(true).custom_flags(libc::O_NONBLOCK);
    // A file server's lease (e.g. Samba's) makes the open fail instead of wait: give it time.
    for _ in 0..100 {
        match opts.open(path) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            opened => return opened,
        }
    }
    opts.open(path)
}

/// Opening a pipe does not wait here.
#[cfg(not(unix))]
fn open_nonblocking(path: &Path) -> io::Result<File> {
    File::open(path)
}

fn read_at_most(from: impl Read, max: usize) -> Result<Vec<u8>, ReadError> {
    let mut bytes = Vec::new();
    from.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(ReadError::TooLarge);
    }
    Ok(bytes)
}

#[derive(Debug)]
pub(crate) enum Base64Error {
    Invalid(base64::DecodeError),
    TooLarge,
}

/// Decode standard base64 of at most `max` bytes; a longer text is refused undecoded.
pub(crate) fn decode_base64(text: &str, max: usize) -> Result<Vec<u8>, Base64Error> {
    let text = text.trim();
    // The estimate counts up to two bytes of padding.
    if base64::decoded_len_estimate(text.len()) > max.saturating_add(2) {
        return Err(Base64Error::TooLarge);
    }
    let bytes = STANDARD.decode(text).map_err(Base64Error::Invalid)?;
    if bytes.len() > max {
        return Err(Base64Error::TooLarge);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_up_to_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        std::fs::write(&path, b"12345").unwrap();
        assert_eq!(read_bounded(&path, 5).unwrap(), b"12345");
        assert!(matches!(read_bounded(&path, 4), Err(ReadError::TooLarge)));
        assert!(matches!(
            read_bounded(dir.path(), 5),
            Err(ReadError::Io(e)) if e.kind() == io::ErrorKind::InvalidInput
        ));
        assert!(matches!(
            read_bounded(&dir.path().join("missing"), 5),
            Err(ReadError::Io(e)) if e.kind() == io::ErrorKind::NotFound
        ));
    }

    /// What [`read_bounded`] meets when the file is swapped for a pipe after its first check.
    #[cfg(unix)]
    #[test]
    fn a_pipe_is_refused_after_opening_without_blocking() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(open_regular(&path).map(|_| ())));
        let opened = rx.recv_timeout(std::time::Duration::from_secs(30));
        let e = opened.expect("the open blocks").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn a_large_file_is_read_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        let bytes: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        assert!(read_bounded(&path, bytes.len()).unwrap() == bytes);
    }

    #[test]
    fn an_endless_reader_stops_at_the_limit() {
        assert!(matches!(
            read_at_most(io::repeat(0), 10),
            Err(ReadError::TooLarge)
        ));
    }

    #[test]
    fn base64_is_bounded_before_decoding() {
        for n in 0..12 {
            let text = STANDARD.encode(vec![7u8; n]);
            assert_eq!(decode_base64(&text, n).unwrap().len(), n);
            if n > 0 {
                let e = decode_base64(&text, n - 1);
                assert!(matches!(e, Err(Base64Error::TooLarge)), "{n}");
            }
        }
        // Too long wins over invalid: the text was not decoded.
        assert!(matches!(
            decode_base64(&"!".repeat(100), 10),
            Err(Base64Error::TooLarge)
        ));
        assert!(matches!(
            decode_base64("!!", 10),
            Err(Base64Error::Invalid(_))
        ));
    }
}
