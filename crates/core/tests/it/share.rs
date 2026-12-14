//! `doc.share_link` and `doc.open_link` (ADR-0057).

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use labely_core::ErrorCode;
use labely_core::commands::template::STARTERS;
use labely_core::file::{from_json, to_json};
use labely_core::share::{self, MAX_JSON_BYTES, MAX_LINK_BYTES, MAX_QR_BYTES, ShareError};
use serde_json::json;

use crate::{add_text, err, ok, session_with_doc};

fn link_of(payload: &[u8]) -> String {
    format!("labely://open#v1.{}", URL_SAFE_NO_PAD.encode(payload))
}

fn deflate(bytes: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(bytes, 10)
}

#[test]
fn every_starter_round_trips_and_fits_a_qr_code() {
    for s in STARTERS {
        let doc = from_json(s.json).unwrap();
        let url = share::encode(&doc).unwrap();
        assert!(url.starts_with("labely://open#v1."), "{}", s.id);
        assert!(url.len() <= MAX_QR_BYTES, "{}: {} bytes", s.id, url.len());
        let back = share::decode(&url).unwrap();
        assert_eq!(to_json(&back).unwrap(), to_json(&doc).unwrap(), "{}", s.id);
    }
}

#[test]
fn share_then_open_makes_a_new_unsaved_identical_document() {
    let mut s = session_with_doc();
    add_text(&mut s, "Árvíztűrő tükörfúrógép {{name}}");
    let first = s.doc(None).unwrap().clone();
    let r = ok(&mut s, "doc.share_link", json!({}));
    let url = r["url"].as_str().unwrap().to_owned();
    assert_eq!(r["bytes"], url.len());
    assert_eq!(r["fits_link"], true);
    assert_eq!(r["fits_qr"], true);
    assert_eq!(r["link_limit"], MAX_LINK_BYTES);
    assert_eq!(r["qr_limit"], MAX_QR_BYTES);
    assert!(r["qr_png_base64"].is_null());

    let e = s.execute("doc.open_link", json!({"url": url}));
    assert!(e.ok, "{:?}", e.error);
    assert!(e.warnings.iter().any(|w| w.contains("opened from a link")));
    let opened = e.result.unwrap();
    assert_eq!(opened["doc_id"], "doc2");
    let got = ok(&mut s, "doc.get", json!({}));
    assert!(got["path"].is_null(), "never tied to a file");
    assert_eq!(got["dirty"], true);
    assert_eq!(
        to_json(s.doc(None).unwrap()).unwrap(),
        to_json(&first).unwrap()
    );
    let list = ok(&mut s, "doc.list", json!({}));
    assert_eq!(
        list["docs"].as_array().unwrap().len(),
        2,
        "the first stays open"
    );
}

#[test]
fn qr_png_is_drawn_when_it_fits() {
    let mut s = session_with_doc();
    let r = ok(&mut s, "doc.share_link", json!({"qr_png": true}));
    let png = STANDARD
        .decode(r["qr_png_base64"].as_str().unwrap())
        .unwrap();
    assert!(png.starts_with(b"\x89PNG"));
}

#[test]
fn an_embedded_image_does_not_fit_a_qr_code() {
    let mut s = session_with_doc();
    // 6 KB that do not compress, behind a PNG signature.
    let mut png = vec![0x89u8, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    let mut x: u32 = 0x1234_5678;
    for _ in 0..6000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        png.push(x as u8);
    }
    ok(
        &mut s,
        "element.add_image",
        json!({"x_mm": 0, "y_mm": 0, "width_mm": 5, "height_mm": 5,
               "data_base64": STANDARD.encode(&png)}),
    );
    let e = s.execute("doc.share_link", json!({"qr_png": true}));
    let r = e.result.unwrap();
    assert_eq!(r["fits_qr"], false);
    assert_eq!(r["fits_link"], true);
    assert!(r["qr_png_base64"].is_null());
    assert!(e.warnings.iter().any(|w| w.contains("QR code holds")));
    let url = r["url"].as_str().unwrap();
    ok(&mut s, "doc.open_link", json!({"url": url}));

    // A larger picture does not fit a link either: no url, a warning, the file instead.
    for _ in 0..12_000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        png.push(x as u8);
    }
    ok(
        &mut s,
        "element.add_image",
        json!({"x_mm": 0, "y_mm": 0, "width_mm": 5, "height_mm": 5,
               "data_base64": STANDARD.encode(&png)}),
    );
    let e = s.execute("doc.share_link", json!({}));
    let r = e.result.unwrap();
    assert_eq!(r["fits_link"], false);
    assert!(r["url"].is_null());
    assert!(r["bytes"].as_u64().unwrap() > MAX_LINK_BYTES as u64);
    assert!(e.warnings.iter().any(|w| w.contains(".labely file")));
}

#[test]
fn bad_links_are_refused_without_a_new_document() {
    let mut s = session_with_doc();
    let good = share::encode(s.doc(None).unwrap()).unwrap();
    let cases = [
        (
            "https://example.com/#v1.AAAA".to_owned(),
            "not a Labely link",
        ),
        ("labely://open#v9.AAAA".to_owned(), "upgrade Labely"),
        ("labely://open#nope".to_owned(), "not a Labely link"),
        (good[..good.len() - 10].to_owned(), "damaged"),
        ("labely://open#v1.!!".to_owned(), "damaged"),
        (link_of(b"not deflate at all"), "damaged"),
        (link_of(&deflate(b"{\"x\":1}")), "format_version"),
        (link_of(&deflate(&[0xff, 0xfe])), "damaged"),
        (
            format!("labely://open#v1.{}", "A".repeat(MAX_LINK_BYTES)),
            "more than",
        ),
    ];
    for (url, expect) in cases {
        let e = err(&mut s, "doc.open_link", json!({"url": url}));
        assert_eq!(e.code, ErrorCode::BadParams, "{url:.40}");
        assert_eq!(e.param.as_deref(), Some("url"));
        assert!(e.message.contains(expect), "{url:.40}: {}", e.message);
    }
    let list = ok(&mut s, "doc.list", json!({}));
    assert_eq!(list["docs"].as_array().unwrap().len(), 1);
}

#[test]
fn a_decompression_bomb_is_stopped_at_the_bound() {
    // 64 MiB of spaces deflate to about 64 KB; even a link-sized part of it inflates past
    // the bound long before the end.
    let big = vec![b' '; MAX_JSON_BYTES + 1];
    let packed = deflate(&big);
    let url = link_of(&packed);
    assert!(url.len() <= MAX_LINK_BYTES, "{}", url.len());
    assert!(matches!(share::decode(&url), Err(ShareError::TooLarge)));
}

#[test]
fn a_newer_document_inside_a_link_asks_for_an_upgrade() {
    let json = br#"{"format_version":99,"name":"x","label":{"width_mm":40,"height_mm":30},"pages":[{"elements":[]}],"next_id":1}"#;
    let e = share::decode(&link_of(&deflate(json))).unwrap_err();
    assert!(e.to_string().contains("upgrade Labely"), "{e}");
}
