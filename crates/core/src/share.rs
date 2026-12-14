//! Share links (ADR-0057): a document carried in a `labely://open#v1.<payload>` URL, with no
//! server. The payload is the compact `.labely` JSON, raw-deflated with `miniz_oxide` and
//! encoded as base64url without padding. Decoding bounds every stage and then runs the normal
//! document parser ([`crate::file::from_json`]), so a link is as untrusted as a file.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use miniz_oxide::inflate::TINFLStatus;
use thiserror::Error;

use crate::document::Document;
use crate::file::{self, FileError};

/// The URL scheme the apps register.
pub const SCHEME: &str = "labely";
/// Everything before the versioned payload. The payload is in the fragment, which a browser
/// never sends to a server, should an `https` fallback page be added later.
pub const LINK_PREFIX: &str = "labely://open#";
/// Version tag of the current payload format.
pub const VERSION: &str = "v1";
/// Longest link, in bytes, that is shared or opened (fits a Windows command line, a
/// messenger and an Android intent comfortably).
pub const MAX_LINK_BYTES: usize = 16 * 1024;
/// Longest link, in bytes, offered as a QR code: the byte-mode capacity of a version 30 QR
/// code at error correction M (137 × 137 modules), which a phone camera reads from a screen
/// or a print. Version 40 at M holds 2331 bytes but is hard to scan.
pub const MAX_QR_BYTES: usize = 1370;
/// The most a payload may inflate to (decompression-bomb bound).
pub const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum ShareError {
    #[error("not a Labely link: expected `{LINK_PREFIX}{VERSION}.…`")]
    NotALink,
    #[error("the link has payload version `{0}`, which this Labely does not read; upgrade Labely")]
    UnknownVersion(String),
    #[error("the link is {0} bytes, more than the {MAX_LINK_BYTES} a link may have")]
    TooLong(usize),
    #[error("the link is damaged or incomplete: {0}")]
    Damaged(String),
    #[error("the link's document is larger than {MAX_JSON_BYTES} bytes")]
    TooLarge,
    #[error(transparent)]
    File(#[from] FileError),
}

/// Encode a document as a share link. The link is not checked against [`MAX_LINK_BYTES`].
pub fn encode(doc: &Document) -> Result<String, ShareError> {
    let json = serde_json::to_vec(doc).map_err(|e| ShareError::Damaged(e.to_string()))?;
    let packed = miniz_oxide::deflate::compress_to_vec(&json, 10);
    Ok(format!(
        "{LINK_PREFIX}{VERSION}.{}",
        URL_SAFE_NO_PAD.encode(packed)
    ))
}

/// The payload of a link: the part after `labely://open#` (the scheme and host in any case,
/// an optional `/` before `#`), or the bare `v1.…` payload.
fn payload(link: &str) -> Result<&str, ShareError> {
    let link = link.trim();
    if let Some((head, rest)) = link.split_once('#') {
        let head = head.trim_end_matches('/');
        return if head.eq_ignore_ascii_case("labely://open") {
            Ok(rest)
        } else {
            Err(ShareError::NotALink)
        };
    }
    if link.contains(':') {
        return Err(ShareError::NotALink);
    }
    Ok(link)
}

/// Decode a share link into a document. Every stage is bounded and the result goes through
/// the `.labely` parser and its validation.
pub fn decode(link: &str) -> Result<Document, ShareError> {
    let len = link.trim().len();
    if len > MAX_LINK_BYTES {
        return Err(ShareError::TooLong(len));
    }
    let body = payload(link)?;
    let (version, data) = body.split_once('.').ok_or(ShareError::NotALink)?;
    if version != VERSION {
        let looks_versioned = version
            .strip_prefix('v')
            .is_some_and(|n| (1..=6).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
        return Err(if looks_versioned {
            ShareError::UnknownVersion(version.to_owned())
        } else {
            ShareError::NotALink
        });
    }
    let packed = URL_SAFE_NO_PAD
        .decode(data.trim_end_matches('='))
        .map_err(|e| ShareError::Damaged(e.to_string()))?;
    let json = miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MAX_JSON_BYTES)
        .map_err(|e| match e.status {
            TINFLStatus::HasMoreOutput => ShareError::TooLarge,
            s => ShareError::Damaged(format!("{s:?}")),
        })?;
    let text = std::str::from_utf8(&json).map_err(|e| ShareError::Damaged(e.to_string()))?;
    Ok(file::from_json(text)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::LabelSpec;

    #[test]
    fn round_trip_and_forms() {
        let d = Document::new("Jar", LabelSpec::default());
        let url = encode(&d).unwrap();
        assert!(url.starts_with("labely://open#v1."), "{url}");
        assert!(
            url[LINK_PREFIX.len()..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        );
        assert_eq!(decode(&url).unwrap(), d);
        let bare = &url[LINK_PREFIX.len()..];
        assert_eq!(decode(bare).unwrap(), d);
        let upper = url.replace("labely://open", "LABELY://Open/");
        assert_eq!(decode(&format!("  {upper}\n")).unwrap(), d);
    }

    #[test]
    fn refuses_bad_links() {
        assert!(matches!(
            decode("https://example.com/#v1.abc"),
            Err(ShareError::NotALink)
        ));
        assert!(matches!(decode("labely:x"), Err(ShareError::NotALink)));
        assert!(matches!(decode("hello"), Err(ShareError::NotALink)));
        assert!(matches!(
            decode("labely://open#v2.AAAA"),
            Err(ShareError::UnknownVersion(v)) if v == "v2"
        ));
        assert!(matches!(
            decode("labely://open#v1.***"),
            Err(ShareError::Damaged(_))
        ));
    }
}
