//! Content helpers for 2D codes: Wi-Fi, contact, e-mail, phone, SMS and link strings
//! (`qr.parse`, `qr.build`, ADR-0060).
//!
//! The helper only writes the code's `data`; the file format does not change. Each content
//! type has one written form, built from public conventions:
//!
//! - *Wi-Fi*: `WIFI:T:<WPA|WEP|nopass>;S:<ssid>;P:<password>;H:true;;` (the ZXing convention).
//!   `\`, `;`, `,`, `:` and `"` are escaped with a backslash in the network name and password.
//!   WPA covers WPA2 and WPA3 too; `P` is left out for an open network, `H` unless hidden.
//! - *Contact*: a vCard 3.0 (RFC 2426) with `N`, `FN`, `ORG`, `TEL`, `EMAIL` and `ADR`; `\`,
//!   `,`, `;` and line breaks are escaped. Lines end in LF.
//! - *E-mail*: a `mailto:` URI (RFC 6068) with a percent-encoded `subject` and `body`.
//! - *Phone*: `tel:` with the spaces removed. *SMS*: `SMSTO:<number>:<message>`.
//! - *Link*: the address as typed, with `https://` in front when it has no scheme.
//! - *Text*: as is.
//!
//! Reading back is lenient: it also takes `T:SAE`, `MECARD:`, `MATMSG:` and `sms:`, and tells
//! whether building the read fields gives the same string back ([`Parsed::exact`]). Data that
//! is none of these is text. `{{bindings}}` are copied without escaping.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a 2D code holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Plain text, written as it is.
    #[default]
    Text,
    /// A web address.
    Url,
    /// A Wi-Fi network to join.
    Wifi,
    /// A contact card (vCard 3.0).
    Contact,
    /// An e-mail to write (`mailto:`).
    Email,
    /// A phone number to call (`tel:`).
    Phone,
    /// A text message to send (`SMSTO:`).
    Sms,
}

impl Kind {
    /// Every kind, in the order the editors offer them.
    pub const ALL: [Kind; 7] = [
        Kind::Text,
        Kind::Url,
        Kind::Wifi,
        Kind::Contact,
        Kind::Email,
        Kind::Phone,
        Kind::Sms,
    ];

    /// The id used in the schema, e.g. `wifi`.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Url => "url",
            Kind::Wifi => "wifi",
            Kind::Contact => "contact",
            Kind::Email => "email",
            Kind::Phone => "phone",
            Kind::Sms => "sms",
        }
    }
}

/// Wi-Fi security, as the `T` field writes it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    /// WPA, WPA2 or WPA3 personal: `T:WPA`.
    #[default]
    Wpa,
    /// WEP: `T:WEP`.
    Wep,
    /// An open network: `T:nopass`, no password.
    Nopass,
}

impl Security {
    fn is_wpa(&self) -> bool {
        *self == Security::Wpa
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The fields of a code's content. Only the fields of `kind` are used; the others are ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Content {
    /// text, url, wifi, contact, email, phone or sms.
    pub kind: Kind,
    /// text: the text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// url: the address; `https://` is added when it has no scheme.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// wifi: the network name (SSID).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ssid: String,
    /// wifi: the password; not written for `nopass`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    /// wifi: wpa (default, also WPA2 and WPA3), wep or nopass.
    #[serde(default, skip_serializing_if = "Security::is_wpa")]
    pub security: Security,
    /// wifi: the network does not broadcast its name.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// contact: the full name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// contact: the company or organisation.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub organisation: String,
    /// contact, phone, sms: the phone number.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub phone: String,
    /// contact, email: the e-mail address.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub email: String,
    /// contact: the postal address; may span lines.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// email: the subject.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
    /// email: the body; sms: the message.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}

impl Content {
    /// Empty content of `kind`.
    pub fn of(kind: Kind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }
}

/// What a [`Problem`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// A required field is empty. An error.
    Empty,
    /// The e-mail address is not `name@domain.tld`. An error.
    Email,
    /// The phone number has other characters than digits, `+`, `*`, `#` and separators. An error.
    Phone,
    /// The network name is longer than the 32 bytes Wi-Fi allows. A warning.
    SsidLength,
    /// A WPA password is not 8 to 63 characters, or a WEP key not 5 or 13 characters or 10 or
    /// 26 hex digits. A warning.
    PasswordLength,
}

/// One problem of a field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Problem {
    /// The field of [`Content`] the problem is in, e.g. `ssid`.
    pub field: String,
    pub kind: ProblemKind,
    /// English sentence naming the field and the rule.
    pub message: String,
}

impl Problem {
    /// Errors are `empty`, `email` and `phone`; the length rules are warnings.
    pub fn is_error(&self) -> bool {
        matches!(
            self.kind,
            ProblemKind::Empty | ProblemKind::Email | ProblemKind::Phone
        )
    }

    fn new(field: &str, kind: ProblemKind, message: String) -> Self {
        Self {
            field: field.to_owned(),
            kind,
            message,
        }
    }
}

/// Content read back from a code's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub content: Content,
    /// Building `content` gives the data back unchanged. When false, the data has parts the
    /// fields do not show (another order, extra vCard properties…), and rewriting it from the
    /// fields drops them.
    pub exact: bool,
}

/// The symbologies the editors offer the content helper for: QR, Data Matrix and Aztec, which
/// phone cameras read. PDF417 is left out, and GS1 codes have the GS1 helper (ADR-0056).
pub fn offered_for(symbology: crate::document::Symbology2d) -> bool {
    use crate::document::Symbology2d as S;
    matches!(symbology, S::Qr | S::DataMatrix | S::Aztec)
}

// ---- building ----

/// The string a code of `c` holds.
pub fn build(c: &Content) -> String {
    match c.kind {
        Kind::Text => c.text.clone(),
        Kind::Url => url(&c.url),
        Kind::Wifi => wifi(c),
        Kind::Contact => vcard(c),
        Kind::Email => mailto(&c.email, &c.subject, &c.message),
        Kind::Phone => format!("tel:{}", number(&c.phone)),
        Kind::Sms => {
            let n = number(&c.phone);
            if c.message.is_empty() {
                format!("SMSTO:{n}")
            } else {
                format!("SMSTO:{n}:{}", c.message)
            }
        }
    }
}

/// Apply `f` to the parts of `s` outside `{{…}}` bindings; bindings are copied as they are.
fn outside_bindings(s: &str, f: impl Fn(&str, &mut String)) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start..].find("}}") else {
            break;
        };
        f(&rest[..start], &mut out);
        out.push_str(&rest[start..start + len + 2]);
        rest = &rest[start + len + 2..];
    }
    f(rest, &mut out);
    out
}

fn has_binding(s: &str) -> bool {
    s.contains("{{")
}

/// A scheme such as `https://`, or one of the schemes without `//` a link may use.
fn has_scheme(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once(':') else {
        return false;
    };
    let well_formed = scheme
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    well_formed
        && (rest.starts_with("//")
            || ["mailto", "tel", "sms", "geo", "market"]
                .iter()
                .any(|k| scheme.eq_ignore_ascii_case(k)))
}

fn url(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() || has_scheme(s) || s.starts_with("{{") {
        s.to_owned()
    } else {
        format!("https://{s}")
    }
}

/// Escape `\ ; , : "` with a backslash (Wi-Fi and MECARD).
fn escape_wifi(s: &str) -> String {
    outside_bindings(s, |part, out| {
        for c in part.chars() {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                out.push('\\');
            }
            out.push(c);
        }
    })
}

fn wifi(c: &Content) -> String {
    let t = match c.security {
        Security::Wpa => "WPA",
        Security::Wep => "WEP",
        Security::Nopass => "nopass",
    };
    let mut s = format!("WIFI:T:{t};S:{};", escape_wifi(&c.ssid));
    if c.security != Security::Nopass {
        s.push_str(&format!("P:{};", escape_wifi(&c.password)));
    }
    if c.hidden {
        s.push_str("H:true;");
    }
    s.push(';');
    s
}

/// Escape a vCard 3.0 text value: `\`, `,`, `;` and line breaks (RFC 2426 §4).
fn escape_vcard(s: &str) -> String {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    outside_bindings(&s, |part, out| {
        for c in part.chars() {
            match c {
                '\\' | ',' | ';' => {
                    out.push('\\');
                    out.push(c);
                }
                '\n' => out.push_str("\\n"),
                c => out.push(c),
            }
        }
    })
}

fn vcard(c: &Content) -> String {
    let mut lines = vec!["BEGIN:VCARD".to_owned(), "VERSION:3.0".to_owned()];
    let name = c.name.trim();
    if !name.is_empty() {
        let n = escape_vcard(name);
        lines.push(format!("N:{n};;;;"));
        lines.push(format!("FN:{n}"));
    }
    for (key, value) in [
        ("ORG", c.organisation.trim()),
        ("TEL", c.phone.trim()),
        ("EMAIL", c.email.trim()),
    ] {
        if !value.is_empty() {
            lines.push(format!("{key}:{}", escape_vcard(value)));
        }
    }
    let address = c.address.trim();
    if !address.is_empty() {
        // PO box; extended; street; locality; region; postal code; country.
        lines.push(format!("ADR:;;{};;;;", escape_vcard(address)));
    }
    lines.push("END:VCARD".to_owned());
    lines.join("\n")
}

/// Percent-encode UTF-8 bytes outside the unreserved set and `keep` (RFC 3986).
fn percent(s: &str, keep: &str) -> String {
    outside_bindings(s, |part, out| {
        for b in part.bytes() {
            let c = char::from(b);
            if c.is_ascii_alphanumeric() || "-._~".contains(c) || (b < 0x80 && keep.contains(c)) {
                out.push(c);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    })
}

fn mailto(to: &str, subject: &str, body: &str) -> String {
    let mut s = format!("mailto:{}", percent(to.trim(), "@+!$'*=,"));
    let mut query = Vec::new();
    if !subject.is_empty() {
        query.push(format!("subject={}", percent(subject, "")));
    }
    if !body.is_empty() {
        // Line breaks are CRLF in a mailto body (RFC 6068 §5).
        let body = body.replace("\r\n", "\n").replace('\n', "\r\n");
        query.push(format!("body={}", percent(&body, "")));
    }
    if !query.is_empty() {
        s.push('?');
        s.push_str(&query.join("&"));
    }
    s
}

/// A phone number without whitespace; bindings kept.
fn number(s: &str) -> String {
    outside_bindings(s.trim(), |part, out| {
        out.extend(part.chars().filter(|c| !c.is_whitespace()));
    })
}

// ---- checking ----

/// `name@domain.tld` with no spaces: a light check, not RFC 5322.
fn email_ok(s: &str) -> bool {
    let Some((local, domain)) = s.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && !s.chars().any(char::is_whitespace)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}

/// Digits, `*`, `#`, a leading `+` and the separators ` -.()/`.
fn phone_ok(s: &str) -> bool {
    let core: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && !"-.()/".contains(*c))
        .collect();
    let digits = core.strip_prefix('+').unwrap_or(&core);
    digits.chars().any(|c| c.is_ascii_digit())
        && digits
            .chars()
            .all(|c| c.is_ascii_digit() || c == '*' || c == '#')
}

/// Every problem of `c`'s fields. Values with `{{bindings}}` are not checked.
pub fn check(c: &Content) -> Vec<Problem> {
    let mut out = Vec::new();
    let empty = |out: &mut Vec<Problem>, field: &str, value: &str, what: &str| {
        if value.trim().is_empty() {
            out.push(Problem::new(
                field,
                ProblemKind::Empty,
                format!("{what} must not be empty"),
            ));
            true
        } else {
            false
        }
    };
    let email = |out: &mut Vec<Problem>, value: &str| {
        let v = value.trim();
        if !v.is_empty() && !has_binding(v) && !email_ok(v) {
            out.push(Problem::new(
                "email",
                ProblemKind::Email,
                format!("`{v}` is not an e-mail address"),
            ));
        }
    };
    let phone = |out: &mut Vec<Problem>, value: &str| {
        let v = value.trim();
        if !v.is_empty() && !has_binding(v) && !phone_ok(v) {
            out.push(Problem::new(
                "phone",
                ProblemKind::Phone,
                format!("`{v}` is not a phone number"),
            ));
        }
    };
    match c.kind {
        Kind::Text => {
            empty(&mut out, "text", &c.text, "the text");
        }
        Kind::Url => {
            empty(&mut out, "url", &c.url, "the address");
        }
        Kind::Wifi => {
            if !empty(&mut out, "ssid", &c.ssid, "the network name") && !has_binding(&c.ssid) {
                let n = c.ssid.len();
                if n > 32 {
                    out.push(Problem::new(
                        "ssid",
                        ProblemKind::SsidLength,
                        format!("the network name has {n} bytes; Wi-Fi allows 32"),
                    ));
                }
            }
            let p = &c.password;
            match c.security {
                Security::Nopass => {}
                Security::Wpa => {
                    let n = p.chars().count();
                    if !empty(&mut out, "password", p, "the password")
                        && !has_binding(p)
                        && !(8..=63).contains(&n)
                    {
                        out.push(Problem::new(
                            "password",
                            ProblemKind::PasswordLength,
                            format!("a WPA password has 8 to 63 characters, not {n}"),
                        ));
                    }
                }
                Security::Wep => {
                    let n = p.chars().count();
                    let hex = p.chars().all(|c| c.is_ascii_hexdigit());
                    let fits = matches!(n, 5 | 13) || (hex && matches!(n, 10 | 26));
                    if !empty(&mut out, "password", p, "the password") && !has_binding(p) && !fits {
                        out.push(Problem::new(
                            "password",
                            ProblemKind::PasswordLength,
                            "a WEP key has 5 or 13 characters, or 10 or 26 hex digits".to_owned(),
                        ));
                    }
                }
            }
        }
        Kind::Contact => {
            let all = [&c.name, &c.organisation, &c.phone, &c.email, &c.address];
            if all.iter().all(|s| s.trim().is_empty()) {
                out.push(Problem::new(
                    "name",
                    ProblemKind::Empty,
                    "a contact needs a name, an organisation, a phone number, an e-mail address \
                     or an address"
                        .to_owned(),
                ));
            }
            phone(&mut out, &c.phone);
            email(&mut out, &c.email);
        }
        Kind::Email => {
            if !empty(&mut out, "email", &c.email, "the e-mail address") {
                email(&mut out, &c.email);
            }
        }
        Kind::Phone | Kind::Sms => {
            if !empty(&mut out, "phone", &c.phone, "the phone number") {
                phone(&mut out, &c.phone);
            }
        }
    }
    out
}

// ---- reading ----

/// `s` without the ASCII prefix `p`, compared without case.
fn strip_ci<'a>(s: &'a str, p: &str) -> Option<&'a str> {
    s.get(..p.len())
        .filter(|h| h.eq_ignore_ascii_case(p))
        .map(|_| &s[p.len()..])
}

/// Read the content of a code's `data`. Anything that is not one of the known forms is text.
pub fn parse(data: &str) -> Parsed {
    let content = read(data).unwrap_or_else(|| Content {
        text: data.to_owned(),
        ..Content::of(Kind::Text)
    });
    Parsed {
        exact: build(&content) == data,
        content,
    }
}

fn read(data: &str) -> Option<Content> {
    let t = data.trim();
    if let Some(rest) = strip_ci(t, "WIFI:") {
        return read_wifi(rest);
    }
    if strip_ci(t, "BEGIN:VCARD").is_some() {
        return read_vcard(t);
    }
    if let Some(rest) = strip_ci(t, "MECARD:") {
        return read_mecard(rest);
    }
    if let Some(rest) = strip_ci(t, "mailto:") {
        return read_mailto(rest);
    }
    if let Some(rest) = strip_ci(t, "MATMSG:") {
        return read_matmsg(rest);
    }
    if let Some(rest) = strip_ci(t, "tel:") {
        return Some(Content {
            phone: rest.to_owned(),
            ..Content::of(Kind::Phone)
        });
    }
    if let Some(rest) = strip_ci(t, "SMSTO:") {
        let (phone, message) = rest.split_once(':').unwrap_or((rest, ""));
        return Some(Content {
            phone: phone.to_owned(),
            message: message.to_owned(),
            ..Content::of(Kind::Sms)
        });
    }
    if let Some(rest) = strip_ci(t, "sms:") {
        let (phone, query) = rest.split_once('?').unwrap_or((rest, ""));
        let message = query_param(query, "body").unwrap_or_default();
        return Some(Content {
            phone: unpercent(phone),
            message,
            ..Content::of(Kind::Sms)
        });
    }
    let web = strip_ci(t, "https://").or_else(|| strip_ci(t, "http://"));
    if web.is_some_and(|r| !r.is_empty()) && !t.chars().any(char::is_whitespace) {
        return Some(Content {
            url: t.to_owned(),
            ..Content::of(Kind::Url)
        });
    }
    None
}

/// Split at `sep` outside backslash escapes, keeping the escapes.
fn split_escaped(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == sep {
            out.push(&s[start..i]);
            start = i + c.len_utf8();
        }
    }
    out.push(&s[start..]);
    out
}

/// Drop the backslash of each escape; a quoted value (`"…"`) loses its quotes.
fn unescape_backslash(s: &str) -> String {
    let s = match s.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        // After an odd number of backslashes the last quote is escaped: it ends no value.
        Some(inner) if inner.chars().rev().take_while(|c| *c == '\\').count() % 2 == 0 => inner,
        _ => s,
    };
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `KEY:value` pairs of a Wi-Fi or MECARD body, keys in upper case, values unescaped.
fn fields(body: &str) -> Vec<(String, String)> {
    split_escaped(body, ';')
        .into_iter()
        .filter_map(|f| {
            let (k, v) = f.split_once(':')?;
            Some((k.trim().to_ascii_uppercase(), unescape_backslash(v)))
        })
        .collect()
}

fn read_wifi(body: &str) -> Option<Content> {
    let mut c = Content::of(Kind::Wifi);
    let mut t: Option<String> = None;
    for (k, v) in fields(body) {
        match k.as_str() {
            "T" => t = Some(v),
            "S" => c.ssid = v,
            "P" => c.password = v,
            "H" => c.hidden = v.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    c.security = match t.as_deref().map(str::to_ascii_uppercase).as_deref() {
        Some("WEP") => Security::Wep,
        Some("NOPASS" | "") => Security::Nopass,
        None if c.password.is_empty() => Security::Nopass,
        // WPA, WPA2, WPA3, SAE and the enterprise types: the password is what matters.
        _ => Security::Wpa,
    };
    Some(c)
}

fn read_vcard(data: &str) -> Option<Content> {
    let cards = crate::vcard::parse(data);
    let row = cards.rows.into_iter().next()?;
    let get = |i: usize| row.get(i).cloned().unwrap_or_default();
    // name, organisation, street, postcode, city, region, country, phone, email
    let place = [get(3), get(4)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let address = [get(2), place, get(5), get(6)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Some(Content {
        name: get(0),
        organisation: get(1),
        address,
        phone: get(7),
        email: get(8),
        ..Content::of(Kind::Contact)
    })
}

fn read_mecard(body: &str) -> Option<Content> {
    let mut c = Content::of(Kind::Contact);
    for (k, v) in fields(body) {
        let (slot, v) = match k.as_str() {
            // `Family,Given` is the usual form.
            "N" => match v.split_once(',') {
                Some((family, given)) => {
                    (&mut c.name, format!("{} {}", given.trim(), family.trim()))
                }
                None => (&mut c.name, v),
            },
            "ORG" => (&mut c.organisation, v),
            "TEL" => (&mut c.phone, v),
            "EMAIL" => (&mut c.email, v),
            "ADR" => (&mut c.address, v),
            _ => continue,
        };
        if slot.is_empty() {
            *slot = v.trim().to_owned();
        }
    }
    Some(c)
}

fn hex(b: u8) -> Option<u8> {
    char::from(b)
        .to_digit(16)
        .and_then(|d| u8::try_from(d).ok())
}

/// Decode `%XX` escapes as UTF-8; a stray `%` stays.
fn unpercent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (
                b.get(i + 1).copied().and_then(hex),
                b.get(i + 2).copied().and_then(hex),
            )
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The decoded value of `key` in a `a=1&b=2` query; CRLF becomes LF.
fn query_param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        k.eq_ignore_ascii_case(key)
            .then(|| unpercent(v).replace("\r\n", "\n"))
    })
}

fn read_mailto(rest: &str) -> Option<Content> {
    let (to, query) = rest.split_once('?').unwrap_or((rest, ""));
    Some(Content {
        email: unpercent(to),
        subject: query_param(query, "subject").unwrap_or_default(),
        message: query_param(query, "body").unwrap_or_default(),
        ..Content::of(Kind::Email)
    })
}

fn read_matmsg(body: &str) -> Option<Content> {
    let mut c = Content::of(Kind::Email);
    for (k, v) in fields(body) {
        match k.as_str() {
            "TO" => c.email = v,
            "SUB" => c.subject = v,
            "BODY" => c.message = v,
            _ => {}
        }
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_are_not_escaped() {
        assert_eq!(escape_wifi("a;{{x:03}};b"), "a\\;{{x:03}}\\;b");
        assert_eq!(percent("a b{{n|upper}}", ""), "a%20b{{n|upper}}");
        assert_eq!(escape_vcard("{{a"), "{{a");
    }

    #[test]
    fn a_quoted_value_ends_at_a_quote_that_is_not_escaped() {
        for (value, want) in [
            (r#""ab""#, "ab"),
            (r#""ab\""#, r#""ab""#),
            (r#""ab\\""#, r"ab\"),
            (r#""ab\\\""#, r#""ab\""#),
            (r#""ab\\\\""#, r"ab\\"),
        ] {
            assert_eq!(unescape_backslash(value), want, "{value}");
        }
    }

    #[test]
    fn schemes() {
        assert!(has_scheme("https://x"));
        assert!(has_scheme("geo:1,2"));
        assert!(!has_scheme("localhost:8080"));
        assert!(!has_scheme("example.com"));
    }
}
