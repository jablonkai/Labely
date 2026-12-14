//! `qr.parse`, `qr.build` and the content builders of `labely_core::qr` (ADR-0060).

use labely_core::ErrorCode;
use labely_core::qr::{self, Content, Kind, ProblemKind, Security};
use serde_json::json;

use crate::{err, ok};

/// `data` builds from `c`, and reads back as exactly `c`.
fn round_trip(c: &Content, data: &str) {
    assert_eq!(qr::build(c), data);
    let back = qr::parse(data);
    assert!(back.exact, "{data:?} is not exact");
    assert_eq!(&back.content, c, "{data:?}");
}

#[test]
fn wifi_escapes_the_zxing_specials() {
    let c = Content {
        ssid: "My;Net,work:\"x\"\\".into(),
        password: "pä;ss:wörd,\\\"".into(),
        ..Content::of(Kind::Wifi)
    };
    round_trip(
        &c,
        "WIFI:T:WPA;S:My\\;Net\\,work\\:\\\"x\\\"\\\\;P:pä\\;ss\\:wörd\\,\\\\\\\";;",
    );
    let open = Content {
        ssid: "Café".into(),
        password: "ignored".into(),
        security: Security::Nopass,
        hidden: true,
        ..Content::of(Kind::Wifi)
    };
    assert_eq!(qr::build(&open), "WIFI:T:nopass;S:Café;H:true;;");
    round_trip(
        &Content {
            password: String::new(),
            ..open
        },
        "WIFI:T:nopass;S:Café;H:true;;",
    );
    round_trip(
        &Content {
            ssid: "Lab".into(),
            password: "0123456789".into(),
            security: Security::Wep,
            ..Content::of(Kind::Wifi)
        },
        "WIFI:T:WEP;S:Lab;P:0123456789;;",
    );
}

#[test]
fn wifi_reads_other_writers() {
    // Another order, WPA3 as SAE, a quoted name.
    let r = qr::parse("WIFI:S:\"Home\";T:SAE;P:secret123;;");
    assert_eq!(r.content.kind, Kind::Wifi);
    assert_eq!(r.content.ssid, "Home");
    assert_eq!(r.content.security, Security::Wpa);
    assert_eq!(r.content.password, "secret123");
    assert!(!r.exact);
    assert_eq!(qr::build(&r.content), "WIFI:T:WPA;S:Home;P:secret123;;");
    // No T and no password: an open network.
    let r = qr::parse("wifi:S:Open;;");
    assert_eq!(r.content.security, Security::Nopass);
}

#[test]
fn contact_is_an_escaped_vcard() {
    let c = Content {
        name: "Doe, Jane; Jr. Ősz".into(),
        organisation: "A\\B, Kft.".into(),
        phone: "+36 1 234 5678".into(),
        email: "jane@example.com".into(),
        address: "Fő utca 1\n1011 Budapest".into(),
        ..Content::of(Kind::Contact)
    };
    round_trip(
        &c,
        "BEGIN:VCARD\nVERSION:3.0\nN:Doe\\, Jane\\; Jr. Ősz;;;;\nFN:Doe\\, Jane\\; Jr. Ősz\n\
         ORG:A\\\\B\\, Kft.\nTEL:+36 1 234 5678\nEMAIL:jane@example.com\n\
         ADR:;;Fő utca 1\\n1011 Budapest;;;;\nEND:VCARD",
    );
    round_trip(
        &Content {
            phone: "112".into(),
            ..Content::of(Kind::Contact)
        },
        "BEGIN:VCARD\nVERSION:3.0\nTEL:112\nEND:VCARD",
    );
}

#[test]
fn contact_reads_other_cards_and_mecard() {
    let card = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada Lovelace\r\nNOTE:keep\r\n\
                ADR;TYPE=work:;;1 Main St;London;;N1;UK\r\nEND:VCARD\r\n";
    let r = qr::parse(card);
    assert_eq!(r.content.kind, Kind::Contact);
    assert_eq!(r.content.name, "Ada Lovelace");
    assert_eq!(r.content.address, "1 Main St\nN1 London\nUK");
    assert!(!r.exact, "the NOTE would be dropped");

    let r = qr::parse("MECARD:N:Lovelace,Ada;TEL:+44 20;EMAIL:ada@example.com;ORG:A\\;B;;");
    assert_eq!(r.content.kind, Kind::Contact);
    assert_eq!(r.content.name, "Ada Lovelace");
    assert_eq!(r.content.phone, "+44 20");
    assert_eq!(r.content.email, "ada@example.com");
    assert_eq!(r.content.organisation, "A;B");
    assert!(!r.exact);

    // A card that cannot be read stays text.
    let r = qr::parse("BEGIN:VCARD\nEND:VCARD");
    assert_eq!(r.content.kind, Kind::Text);
    assert!(r.exact);
}

#[test]
fn email_is_a_percent_encoded_mailto() {
    let c = Content {
        email: "a+b@example.com".into(),
        subject: "Hi & bye? 100%".into(),
        message: "Line 1\nÁ;2".into(),
        ..Content::of(Kind::Email)
    };
    round_trip(
        &c,
        "mailto:a+b@example.com?subject=Hi%20%26%20bye%3F%20100%25&body=Line%201%0D%0A%C3%81%3B2",
    );
    round_trip(
        &Content {
            email: "x@y.org".into(),
            ..Content::of(Kind::Email)
        },
        "mailto:x@y.org",
    );
    let r = qr::parse("MATMSG:TO:a@b.co;SUB:Hi\\: there;BODY:Yo;;");
    assert_eq!(
        (
            r.content.kind,
            r.content.email.as_str(),
            r.content.subject.as_str()
        ),
        (Kind::Email, "a@b.co", "Hi: there")
    );
    assert_eq!(r.content.message, "Yo");
}

#[test]
fn phone_sms_url_and_text() {
    let phone = Content {
        phone: "+36 (1) 234-5678".into(),
        ..Content::of(Kind::Phone)
    };
    assert_eq!(qr::build(&phone), "tel:+36(1)234-5678");
    round_trip(
        &Content {
            phone: "+36(1)234-5678".into(),
            ..Content::of(Kind::Phone)
        },
        "tel:+36(1)234-5678",
    );
    round_trip(
        &Content {
            phone: "+3612345".into(),
            message: "Meet at 5: ok? ű".into(),
            ..Content::of(Kind::Sms)
        },
        "SMSTO:+3612345:Meet at 5: ok? ű",
    );
    round_trip(
        &Content {
            phone: "112".into(),
            ..Content::of(Kind::Sms)
        },
        "SMSTO:112",
    );
    let r = qr::parse("sms:+123?body=Hi%20there");
    assert_eq!(
        (
            r.content.kind,
            r.content.phone.as_str(),
            r.content.message.as_str()
        ),
        (Kind::Sms, "+123", "Hi there")
    );

    let url = Content {
        url: " example.com/a?b=1 ".into(),
        ..Content::of(Kind::Url)
    };
    assert_eq!(qr::build(&url), "https://example.com/a?b=1");
    for kept in ["ftp://files.example.com", "{{link}}", "geo:47.5,19.04"] {
        let c = Content {
            url: kept.into(),
            ..Content::of(Kind::Url)
        };
        assert_eq!(qr::build(&c), kept);
    }
    round_trip(
        &Content {
            url: "https://example.com/ü?q=1;2".into(),
            ..Content::of(Kind::Url)
        },
        "https://example.com/ü?q=1;2",
    );

    for text in ["hello: world; \"x\"\n\\", "https://", "WIFI is down", ""] {
        round_trip(
            &Content {
                text: text.into(),
                ..Content::of(Kind::Text)
            },
            text,
        );
    }
}

#[test]
fn checks_name_the_field() {
    let kinds = |c: &Content| -> Vec<(String, ProblemKind, bool)> {
        qr::check(c)
            .into_iter()
            .map(|p| {
                let e = p.is_error();
                (p.field, p.kind, e)
            })
            .collect()
    };
    let wifi = Content {
        password: "short".into(),
        ..Content::of(Kind::Wifi)
    };
    assert_eq!(
        kinds(&wifi),
        [
            ("ssid".into(), ProblemKind::Empty, true),
            ("password".into(), ProblemKind::PasswordLength, false),
        ]
    );
    let long = Content {
        ssid: "ő".repeat(17),
        security: Security::Wep,
        password: "abcde".into(),
        ..Content::of(Kind::Wifi)
    };
    assert_eq!(
        kinds(&long),
        [("ssid".into(), ProblemKind::SsidLength, false)]
    );
    let mail = Content {
        email: "not mail@x".into(),
        ..Content::of(Kind::Email)
    };
    assert_eq!(kinds(&mail), [("email".into(), ProblemKind::Email, true)]);
    let phone = Content {
        phone: "call me".into(),
        ..Content::of(Kind::Sms)
    };
    assert_eq!(kinds(&phone), [("phone".into(), ProblemKind::Phone, true)]);
    assert_eq!(
        kinds(&Content::of(Kind::Contact)),
        [("name".into(), ProblemKind::Empty, true)]
    );
    // Bindings are filled at print time and not checked.
    let bound = Content {
        email: "{{mail}}".into(),
        ..Content::of(Kind::Email)
    };
    assert!(qr::check(&bound).is_empty());
    assert_eq!(qr::build(&bound), "mailto:{{mail}}");
}

#[test]
fn commands_build_and_parse() {
    let mut s = labely_testkit::test_session();
    let r = ok(
        &mut s,
        "qr.build",
        json!({"kind": "wifi", "ssid": "Home;1", "password": "secret123", "hidden": true}),
    );
    assert_eq!(r["data"], "WIFI:T:WPA;S:Home\\;1;P:secret123;H:true;;");
    assert_eq!(r["ok"], true);
    assert_eq!(r["problems"], json!([]));

    let r = ok(&mut s, "qr.parse", json!({"data": r["data"]}));
    assert_eq!(
        r["content"],
        json!({"kind": "wifi", "ssid": "Home;1", "password": "secret123", "hidden": true})
    );
    assert_eq!(r["exact"], true);

    let r = ok(
        &mut s,
        "qr.build",
        json!({"kind": "email", "email": "nope"}),
    );
    assert_eq!(r["ok"], false);
    assert_eq!(r["problems"][0]["field"], "email");
    assert_eq!(r["problems"][0]["kind"], "email");
    assert_eq!(
        r["problems"][0]["message"],
        "`nope` is not an e-mail address"
    );

    let r = ok(&mut s, "qr.parse", json!({"data": "just text"}));
    assert_eq!(r["content"], json!({"kind": "text", "text": "just text"}));

    let e = err(&mut s, "qr.build", json!({"kind": "fax"}));
    assert_eq!(e.code, ErrorCode::BadParams);
    let e = err(&mut s, "qr.build", json!({"kind": "wifi", "pasword": "x"}));
    assert_eq!(e.code, ErrorCode::BadParams);
}

/// The Wi-Fi starter holds the builder's output, so the helpers show its fields.
#[test]
fn wifi_starter_uses_the_builder() {
    let starter = labely_core::commands::template::STARTERS
        .iter()
        .find(|t| t.id == "wifi")
        .expect("wifi starter");
    let doc: serde_json::Value = serde_json::from_str(starter.json).expect("json");
    let data = doc["pages"][0]["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|e| e["type"] == "code2d")
        .and_then(|e| e["data"].as_str())
        .expect("code2d");
    let c = Content {
        ssid: "MyNetwork".into(),
        password: "secret123".into(),
        ..Content::of(Kind::Wifi)
    };
    round_trip(&c, data);
}
