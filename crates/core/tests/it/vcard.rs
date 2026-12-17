//! vCard files and contacts as a data source: `data.attach_vcard` (ADR-0055).

use labely_core::commands::{binding_values, interpolate};
use labely_core::vcard::{COLUMNS, MAX_LINE, decode, parse};
use labely_core::{ErrorCode, Policy};
use serde_json::json;

use crate::{elements, err, ok, session_with_doc};

/// Row of `name, organisation, street, postcode, city, region, country, phone, email`.
fn row(cells: [&str; 9]) -> Vec<String> {
    cells.map(str::to_owned).to_vec()
}

/// Apple Contacts, vCard 3.0: grouped properties, `TYPE=pref`, a two-line street, escapes.
const APPLE: &str = "BEGIN:VCARD\r\n\
VERSION:3.0\r\n\
PRODID:-//Apple Inc.//macOS 15.0//EN\r\n\
N:Example;Jane;Q.;Dr.;\r\n\
FN:Dr. Jane Q. Example\r\n\
ORG:Example\\, Ltd.;Shipping\r\n\
item1.EMAIL;type=INTERNET;type=HOME:jane@home.example\r\n\
item2.EMAIL;type=INTERNET;type=WORK;type=pref:jane@work.example\r\n\
TEL;type=CELL;type=VOICE:+36 30 123 4567\r\n\
item3.ADR;type=HOME:;;1 Home Road;Hometown;;1111;Hungary\r\n\
item3.X-ABADR:hu\r\n\
item4.ADR;type=WORK;type=pref:;;12 Sample Street\\nBuilding B;Sampletown;CA;94000;USA\r\n\
NOTE:Line one\\nline two\\; with semicolon\r\n\
END:VCARD\r\n";

#[test]
fn apple_3_0_picks_the_preferred_address_and_email() {
    let c = parse(APPLE);
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
    assert_eq!(
        c.rows,
        vec![row([
            "Dr. Jane Q. Example",
            "Example, Ltd., Shipping",
            "12 Sample Street\nBuilding B",
            "94000",
            "Sampletown",
            "CA",
            "USA",
            "+36 30 123 4567",
            "jane@work.example",
        ])]
    );
}

#[test]
fn vcard_2_1_quoted_printable_with_charsets_and_soft_breaks() {
    let text = "BEGIN:VCARD\n\
VERSION:2.1\n\
N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=C3=81rp=C3=A1d;Kov=C3=A1cs;;;\n\
FN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Kov=C3=A1cs =C3=81rp=C3=A1d\n\
ADR;HOME;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:;;F=F5 utca 1.=0D=0A=\n\
2. emelet;Budapest;;1011;Magyarorsz=E1g\n\
TEL;WORK;VOICE:+36 1 234 5678\n\
TEL;PREF;CELL:+36 30 000 0000\n\
EMAIL;INTERNET:arpad@example.hu\n\
END:VCARD\n";
    let c = parse(text);
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
    assert_eq!(
        c.rows,
        vec![row([
            "Kovács Árpád",
            "",
            "Fõ utca 1.\n2. emelet",
            "1011",
            "Budapest",
            "",
            "Magyarország",
            "+36 30 000 0000",
            "arpad@example.hu",
        ])]
    );
}

#[test]
fn vcard_4_0_pref_params_uris_and_folded_lines() {
    let text = "BEGIN:VCARD\r\n\
VERSION:4.0\r\n\
N:Doe;John;;;\r\n\
TEL;VALUE=uri;TYPE=home;PREF=2:tel:+1-555-0100\r\n\
TEL;VALUE=uri;TYPE=work;PREF=1:tel:+1-555-0199\r\n\
EMAIL:mailto:john@example.com\r\n\
ADR;TYPE=home:;Apt 4;742 Evergreen\r\n  Terrace;Springfield;OR;97\r\n\t403;USA\r\n\
END:VCARD\r\n";
    let c = parse(text);
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
    // No FN: the name comes from N.
    assert_eq!(
        c.rows,
        vec![row([
            "John Doe",
            "",
            "742 Evergreen Terrace\nApt 4",
            "97403",
            "Springfield",
            "OR",
            "USA",
            "+1-555-0199",
            "john@example.com",
        ])]
    );
}

#[test]
fn several_cards_a_bom_and_a_malformed_card() {
    let text = "\u{feff}BEGIN:VCARD\nVERSION:3.0\nFN:One\nEND:VCARD\n\
BEGIN:VCARD\nVERSION:3.0\nFN:Broken\nthis line has no colon\nEND:VCARD\n\
BEGIN:VCARD\nVERSION:3.0\nEND:VCARD\n\
begin:vcard\nversion:3.0\nfn:Three\nemail:three@example.com\nend:vcard\n\
BEGIN:VCARD\nVERSION:3.0\nFN:Unfinished\n";
    let c = parse(text);
    assert_eq!(c.found, 5);
    assert_eq!(c.rows.len(), 2);
    assert_eq!(c.rows[0][0], "One");
    assert_eq!(c.rows[1][0], "Three");
    assert_eq!(c.rows[1][8], "three@example.com");
    assert_eq!(c.warnings.len(), 3, "{:?}", c.warnings);
    assert!(c.warnings[0].starts_with("card 2:"), "{:?}", c.warnings);
    assert!(
        c.warnings[1].contains("card 3 is empty"),
        "{:?}",
        c.warnings
    );
    assert!(
        c.warnings[2].contains("card 5 has no END"),
        "{:?}",
        c.warnings
    );
}

#[test]
fn nested_agent_cards_do_not_leak() {
    let text = "BEGIN:VCARD\nVERSION:2.1\nFN:Boss\n\
AGENT:\nBEGIN:VCARD\nVERSION:2.1\nFN:Assistant\nTEL:1\nEND:VCARD\n\
TEL:2\nEND:VCARD\n";
    let c = parse(text);
    assert_eq!(c.rows.len(), 1);
    assert_eq!(c.rows[0][0], "Boss");
    assert_eq!(c.rows[0][7], "2");
}

#[test]
fn oversize_lines_and_files_are_bounded() {
    // A huge photo is dropped without a word; the card still reads.
    let photo = "A".repeat(MAX_LINE * 3);
    let text = format!(
        "BEGIN:VCARD\nVERSION:3.0\nFN:Pic\nPHOTO;ENCODING=b;TYPE=JPEG:{photo}\nEND:VCARD\n"
    );
    let c = parse(&text);
    assert_eq!(c.rows.len(), 1);
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
    // A huge name skips its card with a warning.
    let name = "N".repeat(MAX_LINE + 1);
    let text = format!("BEGIN:VCARD\nFN:{name}\nEND:VCARD\nBEGIN:VCARD\nFN:Ok\nEND:VCARD\n");
    let c = parse(&text);
    assert_eq!(c.rows, vec![row(["Ok", "", "", "", "", "", "", "", ""])]);
    assert!(c.warnings[0].contains("longer than"), "{:?}", c.warnings);

    // More cards than a data source holds is refused, not truncated silently.
    let many = "BEGIN:VCARD\nFN:x\nEND:VCARD\n".repeat(10_001);
    let mut s = session_with_doc();
    let e = err(&mut s, "data.attach_vcard", json!({"text": many}));
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(e.message.contains("10000"), "{}", e.message);
}

/// Soft line breaks go on past the point where a long line is cut off.
#[test]
fn overlong_quoted_printable_property_keeps_its_card() {
    for name in ["PHOTO", "FN"] {
        let data = "=FF=D8=00=41=\r\n".repeat(MAX_LINE / 12 * 3);
        let text = format!(
            "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Pic\r\n\
             {name};ENCODING=QUOTED-PRINTABLE:{data}=D9\r\nTEL:1\r\nEND:VCARD\r\n"
        );
        let c = parse(&text);
        if name == "PHOTO" {
            assert!(c.warnings.is_empty(), "{:?}", c.warnings);
            assert_eq!(c.rows, vec![row(["Pic", "", "", "", "", "", "", "1", ""])]);
        } else {
            assert!(c.rows.is_empty());
            assert!(c.warnings[0].contains("FN is longer"), "{:?}", c.warnings);
        }
    }
}

#[test]
fn decode_handles_bom_utf16_and_latin1() {
    assert_eq!(decode(b"\xEF\xBB\xBFFN:\xC3\xA9"), "FN:é");
    assert_eq!(decode(b"FN:\xE9"), "FN:é");
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain("FN:é".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    assert_eq!(decode(&utf16), "FN:é");
}

#[test]
fn attach_vcard_inline_and_from_a_file() {
    let mut s = session_with_doc();
    let r = ok(&mut s, "data.attach_vcard", json!({"text": APPLE}));
    assert_eq!(r["columns"], json!(COLUMNS));
    assert_eq!(r["row_count"], 1);
    assert!(r.get("origin").is_none());
    assert_eq!(r["preview"][0][0], "Dr. Jane Q. Example");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("friends.vcf");
    std::fs::write(
        &path,
        "BEGIN:VCARD\nVERSION:3.0\nFN:A\nEND:VCARD\nBEGIN:VCARD\nVERSION:3.0\nFN:B\nbad\nEND:VCARD\n",
    )
    .unwrap();
    let env = s.execute("data.attach_vcard", json!({"path": path.to_str().unwrap()}));
    assert!(env.ok, "{:?}", env.error);
    let r = env.result.unwrap();
    assert_eq!(r["origin"], "friends.vcf");
    assert_eq!(r["row_count"], 1);
    assert!(env.warnings.iter().any(|w| w.starts_with("card 2:")));
    assert!(env.warnings.iter().any(|w| w.contains("replaced")));
    // Undo brings the previous contacts back.
    ok(&mut s, "history.undo", json!({}));
    assert_eq!(
        s.doc(None).unwrap().data.as_ref().unwrap().rows[0][0],
        "Dr. Jane Q. Example"
    );
}

#[test]
fn attach_vcard_errors() {
    let mut s = session_with_doc();
    let e = err(&mut s, "data.attach_vcard", json!({}));
    assert_eq!(e.code, ErrorCode::BadParams);
    let e = err(
        &mut s,
        "data.attach_vcard",
        json!({"text": "a", "path": "b.vcf"}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    let e = err(
        &mut s,
        "data.attach_vcard",
        json!({"text": "name,city\nA,B\n"}),
    );
    assert_eq!(e.code, ErrorCode::BadParams);
    assert_eq!(e.param.as_deref(), Some("text"));
    let e = err(
        &mut s,
        "data.attach_vcard",
        json!({"path": "/nope/none.vcf"}),
    );
    assert!(
        matches!(e.code, ErrorCode::NotFound | ErrorCode::Forbidden),
        "{e:?}"
    );

    // ADR-0012: the path goes through the session policy.
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let path = outside.path().join("x.vcf");
    std::fs::write(&path, APPLE).unwrap();
    s.set_policy(Policy::restricted(vec![root.path().to_path_buf()]));
    let e = err(
        &mut s,
        "data.attach_vcard",
        json!({"path": path.to_str().unwrap()}),
    );
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(e.param.as_deref(), Some("path"));
}

#[test]
fn contact_address_starter_leaves_no_blank_lines() {
    let mut s = labely_testkit::test_session();
    ok(
        &mut s,
        "template.new",
        json!({"ref": "starter:contact-address"}),
    );
    let check = ok(&mut s, "doc.check", json!({}));
    assert_eq!(check["ok"], true, "{check}");
    let card = "BEGIN:VCARD\nVERSION:3.0\nFN:Bob Plain\nADR:;;1 Road;Town;;;\nEND:VCARD\n";
    ok(
        &mut s,
        "data.attach_vcard",
        json!({"text": format!("{APPLE}{card}")}),
    );
    let doc = s.doc(None).unwrap();
    let texts: Vec<String> = elements(&s)
        .into_iter()
        .filter_map(|e| e["text"].as_str().map(str::to_owned))
        .collect();
    let print = |record: usize| -> Vec<String> {
        let values = binding_values(doc, Some(record), 0);
        texts.iter().map(|t| interpolate(t, &values)).collect()
    };
    assert_eq!(
        print(0),
        [
            "Dr. Jane Q. Example",
            "Example, Ltd., Shipping\n12 Sample Street\nBuilding B\n94000 Sampletown\nCA\nUSA"
        ]
    );
    assert_eq!(print(1), ["Bob Plain", "1 Road\n Town"]);
}
