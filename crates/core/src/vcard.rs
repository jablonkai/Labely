//! A small vCard reader for address labels: `data.attach_vcard` (ADR-0055).
//!
//! It reads vCard 2.1, 3.0 and 4.0 as Apple Contacts, Google Contacts and Android export them
//! and maps each card to one row of [`COLUMNS`]. Only what an address label needs is read:
//! `FN`/`N`, `ORG`, `ADR`, `TEL` and `EMAIL`. Everything else (photos, notes, birthdays) is
//! skipped.
//!
//! The input is untrusted: a logical line is cut off at [`MAX_LINE`] bytes, at most
//! [`MAX_CARDS`] cards are read, and a card that cannot be read is skipped with a warning
//! instead of failing the whole file. Nothing here panics.

/// The columns of a vCard data source, in order. Bind them as `{{name}}`, `{{street}}`….
pub const COLUMNS: [&str; 9] = [
    "name",
    "organisation",
    "street",
    "postcode",
    "city",
    "region",
    "country",
    "phone",
    "email",
];

/// Longest logical (unfolded) line kept, in bytes. Longer lines are mostly inline photos;
/// they are dropped, with a warning when the property is one that is read.
pub const MAX_LINE: usize = 16 * 1024;
/// Most cards read: one more than the data source holds, so the caller sees the overflow.
pub const MAX_CARDS: usize = crate::commands::data::MAX_ROWS + 1;
/// Most warnings about single cards; the rest are counted in one more warning.
const MAX_CARD_WARNINGS: usize = 20;

/// The cards of a file as rows of [`COLUMNS`], and what was skipped.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Cards {
    pub rows: Vec<Vec<String>>,
    pub warnings: Vec<String>,
    /// Number of `BEGIN:VCARD` blocks seen, read or skipped.
    pub found: usize,
}

/// Decode a vCard file: UTF-8 (with or without a BOM), UTF-16 with a BOM, else Latin-1.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => latin1(bytes),
    }
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// Read every card of `text`.
pub fn parse(text: &str) -> Cards {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = Cards::default();
    let mut skipped = 0usize;
    let mut card: Option<Card> = None;
    // Depth of nested cards (vCard 2.1 `AGENT`); their properties are not the outer card's.
    let mut nested = 0usize;
    for line in logical_lines(text) {
        let Line { text: l, too_long } = line;
        let upper_start = |p: &str| l.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
        let is_begin = upper_start("BEGIN:VCARD") && l[11..].trim().is_empty();
        let is_end = upper_start("END:VCARD") && l[9..].trim().is_empty();
        if is_begin {
            if card.is_some() {
                nested += 1;
                continue;
            }
            out.found += 1;
            if out.rows.len() >= MAX_CARDS {
                break;
            }
            card = Some(Card::new(out.found));
            continue;
        }
        if is_end {
            if nested > 0 {
                nested -= 1;
                continue;
            }
            if let Some(c) = card.take() {
                match c.finish() {
                    Ok(row) => out.rows.push(row),
                    Err(why) => {
                        skipped += 1;
                        if skipped <= MAX_CARD_WARNINGS {
                            out.warnings.push(why);
                        }
                    }
                }
            }
            continue;
        }
        if nested > 0 {
            continue;
        }
        let Some(c) = card.as_mut() else {
            // Text outside a card is ignored.
            continue;
        };
        if l.trim().is_empty() {
            continue;
        }
        c.line(&l, too_long);
    }
    if let Some(c) = card {
        skipped += 1;
        if skipped <= MAX_CARD_WARNINGS {
            out.warnings
                .push(format!("card {} has no END:VCARD; skipped", c.number));
        }
    }
    if skipped > MAX_CARD_WARNINGS {
        out.warnings.push(format!(
            "{} more cards were skipped",
            skipped - MAX_CARD_WARNINGS
        ));
    }
    out
}

struct Line {
    text: String,
    /// The line was longer than [`MAX_LINE`] and is cut off.
    too_long: bool,
}

/// Physical lines joined into logical ones: a line starting with a space or a tab continues
/// the previous one (RFC 6350 §3.2, RFC 2425 §5.8.1), and a quoted-printable value ending in
/// `=` continues on the next line (vCard 2.1 soft line breaks).
fn logical_lines(text: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut qp_open = false;
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let folded = raw.starts_with([' ', '\t']);
        let target = match out.last_mut() {
            Some(last) if folded => Some((last, &raw[1..])),
            Some(last) if qp_open => Some((last, raw)),
            _ => None,
        };
        if let Some((last, rest)) = target {
            if qp_open && last.text.ends_with('=') {
                last.text.pop();
            }
            push_capped(last, rest);
        } else {
            let mut l = Line {
                text: String::new(),
                too_long: false,
            };
            push_capped(&mut l, raw);
            out.push(l);
        }
        // Asked of the raw line: the text of a line that is too long is cut off.
        qp_open = raw.ends_with('=')
            && (qp_open || out.last().is_some_and(|l| is_quoted_printable(&l.text)));
    }
    out
}

fn push_capped(line: &mut Line, s: &str) {
    if line.too_long {
        return;
    }
    if line.text.len() + s.len() > MAX_LINE {
        line.too_long = true;
        let mut end = MAX_LINE.saturating_sub(line.text.len()).min(s.len());
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        line.text.push_str(&s[..end]);
    } else {
        line.text.push_str(s);
    }
}

/// Whether the parameters of a content line name quoted-printable encoding.
fn is_quoted_printable(line: &str) -> bool {
    let head = split_unquoted(line, ':').map_or(line, |(h, _)| h);
    head.to_ascii_uppercase().contains("QUOTED-PRINTABLE")
}

/// Split `s` at the first `sep` outside double quotes.
fn split_unquoted(s: &str, sep: char) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            c if c == sep && !quoted => return Some((&s[..i], &s[i + c.len_utf8()..])),
            _ => {}
        }
    }
    None
}

/// One property with what the reader uses of its parameters.
struct Property {
    name: String,
    value: String,
    /// `TYPE=pref` or `PREF=n`; lower is preferred, 101 when not preferred.
    pref: u32,
}

/// Parse `[group.]NAME[;param…]:value` and decode its value.
fn property(line: &str) -> Option<Property> {
    let (head, raw) = split_unquoted(line, ':')?;
    let mut parts = head.split(';');
    let name = parts.next()?.trim();
    let name = name.rsplit('.').next().unwrap_or(name).to_ascii_uppercase();
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return None;
    }
    let mut pref = 101;
    let mut qp = false;
    let mut charset: Option<String> = None;
    for p in parts {
        let (key, val) = p.split_once('=').unwrap_or(("TYPE", p));
        let key = key.trim().to_ascii_uppercase();
        let val = val.trim().trim_matches('"');
        match key.as_str() {
            "TYPE" => {
                for t in val.split(',') {
                    let t = t.trim();
                    if t.eq_ignore_ascii_case("pref") {
                        pref = pref.min(1);
                    } else if t.eq_ignore_ascii_case("quoted-printable") {
                        qp = true;
                    }
                }
            }
            "PREF" => {
                if let Ok(n) = val.parse::<u32>() {
                    pref = pref.min(n.clamp(1, 100));
                }
            }
            "ENCODING" => qp = val.eq_ignore_ascii_case("quoted-printable"),
            "CHARSET" => charset = Some(val.to_ascii_lowercase()),
            _ => {}
        }
    }
    let value = if qp {
        let bytes = quoted_printable(raw);
        match charset.as_deref() {
            Some("iso-8859-1" | "latin1" | "latin-1" | "windows-1252" | "cp1252") => latin1(&bytes),
            _ => match String::from_utf8(bytes) {
                Ok(s) => s,
                Err(e) => latin1(e.as_bytes()),
            },
        }
    } else {
        raw.to_owned()
    };
    Some(Property { name, value, pref })
}

/// Decode quoted-printable text; an `=` not followed by two hex digits is kept as it is.
fn quoted_printable(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'=' {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (
                b.get(i + 1).copied().and_then(hex),
                b.get(i + 2).copied().and_then(hex),
            ) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// Split a structured value at unescaped `;` and unescape each component.
fn components(value: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => push(&mut out, '\n'),
                Some(other) => push(&mut out, other),
                None => {}
            },
            ';' => out.push(String::new()),
            c => push(&mut out, c),
        }
    }
    out.into_iter().map(|s| clean(&s)).collect()
}

fn push(out: &mut [String], c: char) {
    if let Some(last) = out.last_mut() {
        last.push(c);
    }
}

/// An unstructured value, unescaped.
fn text(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    clean(&out)
}

/// Line breaks as `\n`, control characters dropped, every line trimmed, blank lines removed.
fn clean(s: &str) -> String {
    s.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|l| {
            l.chars()
                .filter(|c| !c.is_control() || *c == '\t')
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Join the non-empty `parts` with `sep`.
fn join(parts: &[&str], sep: &str) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(sep)
}

/// A value with its preference and position, so the preferred or else the first one wins.
struct Ranked<T> {
    pref: u32,
    value: T,
}

fn better<T>(slot: &mut Option<Ranked<T>>, pref: u32, value: T) {
    if slot.as_ref().is_none_or(|r| pref < r.pref) {
        *slot = Some(Ranked { pref, value });
    }
}

/// The street, city… of one `ADR`.
struct Address {
    street: String,
    postcode: String,
    city: String,
    region: String,
    country: String,
}

/// The fields of one card while it is read.
struct Card {
    number: usize,
    fn_: Option<String>,
    n: Option<String>,
    org: Option<String>,
    adr: Option<Ranked<Address>>,
    tel: Option<Ranked<String>>,
    email: Option<Ranked<String>>,
    bad: Option<String>,
}

impl Card {
    fn new(number: usize) -> Self {
        Self {
            number,
            fn_: None,
            n: None,
            org: None,
            adr: None,
            tel: None,
            email: None,
            bad: None,
        }
    }

    fn line(&mut self, line: &str, too_long: bool) {
        let Some(p) = property(line) else {
            if self.bad.is_none() {
                let shown: String = line.chars().take(40).collect();
                self.bad = Some(format!(
                    "card {}: `{shown}` is not a vCard property; skipped",
                    self.number
                ));
            }
            return;
        };
        if too_long {
            if matches!(
                p.name.as_str(),
                "FN" | "N" | "ORG" | "ADR" | "TEL" | "EMAIL"
            ) && self.bad.is_none()
            {
                self.bad = Some(format!(
                    "card {}: its {} is longer than {} KiB; skipped",
                    self.number,
                    p.name,
                    MAX_LINE / 1024
                ));
            }
            return;
        }
        match p.name.as_str() {
            "FN" => {
                let v = text(&p.value);
                if self.fn_.is_none() && !v.is_empty() {
                    self.fn_ = Some(v);
                }
            }
            "N" => {
                // Family; given; additional; prefixes; suffixes.
                let c = components(&p.value);
                let get = |i: usize| c.get(i).map_or("", String::as_str);
                let name = join(&[get(3), get(1), get(2), get(0), get(4)], " ");
                if self.n.is_none() && !name.is_empty() {
                    self.n = Some(name);
                }
            }
            "ORG" => {
                let c = components(&p.value);
                let parts: Vec<&str> = c.iter().map(String::as_str).collect();
                let org = join(&parts, ", ");
                if self.org.is_none() && !org.is_empty() {
                    self.org = Some(org);
                }
            }
            "ADR" => {
                // PO box; extended address; street; locality; region; postal code; country.
                let c = components(&p.value);
                let get = |i: usize| c.get(i).map_or("", String::as_str);
                let a = Address {
                    street: join(&[get(2), get(1), get(0)], "\n"),
                    city: get(3).to_owned(),
                    region: get(4).to_owned(),
                    postcode: get(5).to_owned(),
                    country: get(6).to_owned(),
                };
                let empty = [&a.street, &a.city, &a.region, &a.postcode, &a.country]
                    .iter()
                    .all(|s| s.is_empty());
                if !empty {
                    better(&mut self.adr, p.pref, a);
                }
            }
            "TEL" => {
                let v = text(&p.value);
                let v = v
                    .strip_prefix("tel:")
                    .or_else(|| v.strip_prefix("TEL:"))
                    .unwrap_or(&v)
                    .to_owned();
                if !v.is_empty() {
                    better(&mut self.tel, p.pref, v);
                }
            }
            "EMAIL" => {
                let v = text(&p.value);
                let v = v.strip_prefix("mailto:").unwrap_or(&v).to_owned();
                if !v.is_empty() {
                    better(&mut self.email, p.pref, v);
                }
            }
            _ => {}
        }
    }

    fn finish(self) -> Result<Vec<String>, String> {
        if let Some(why) = self.bad {
            return Err(why);
        }
        let name = self.fn_.or(self.n).unwrap_or_default();
        let org = self.org.unwrap_or_default();
        let adr = self.adr.map(|r| r.value);
        let tel = self.tel.map(|r| r.value).unwrap_or_default();
        let email = self.email.map(|r| r.value).unwrap_or_default();
        let (street, postcode, city, region, country) = match adr {
            Some(a) => (a.street, a.postcode, a.city, a.region, a.country),
            None => Default::default(),
        };
        let row = vec![
            name, org, street, postcode, city, region, country, tel, email,
        ];
        if row.iter().all(String::is_empty) {
            return Err(format!("card {} is empty; skipped", self.number));
        }
        Ok(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_unescape() {
        assert_eq!(
            components(r"a\;b;c\,d;e\nf;\\"),
            vec!["a;b", "c,d", "e\nf", "\\"]
        );
    }

    #[test]
    fn quoted_printable_keeps_stray_equals() {
        assert_eq!(quoted_printable("a=3Db=zz="), b"a=b=zz=".to_vec());
    }
}
