//! Size-bounded reads of files and base64 params.

use std::fs::File;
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
/// refused before it is opened: opening a pipe nobody writes to never returns.
pub(crate) fn read_bounded(path: &Path, max: usize) -> Result<Vec<u8>, ReadError> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file").into());
    }
    let file = File::open(path)?;
    if file.metadata()?.len() > max as u64 {
        return Err(ReadError::TooLarge);
    }
    // The file may still grow, and some report no length.
    read_at_most(file, max)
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
