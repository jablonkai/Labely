//! The `{{name}}` binding syntax and its modifiers (ADR-0049):
//! `{{name[:format][|modifier]…}}` with the modifiers `default=text`, `upper`, `lower` and
//! `skipline`. Every binding parser of the workspace goes through this module.

use std::borrow::Cow;

use crate::document::{Element, ElementKind};

/// Widest zero padding a number format may ask for.
pub const MAX_WIDTH: usize = 64;
/// Most decimals a number format may ask for.
pub const MAX_DECIMALS: usize = 12;

/// The modifiers, as error messages and hints list them.
pub const MODIFIERS: &str = "default=text, upper, lower, skipline";

/// Letter case of the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Upper,
    Lower,
}

/// Number format of a binding: `05` pads with zeros to 5 characters, `.2` rounds to two
/// decimals, `08.2` does both. A value that is not a plain decimal number is left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberFormat {
    /// Smallest length, filled with zeros after the sign; 0 for none.
    pub width: usize,
    /// Decimals to round to (half away from zero); `None` keeps the value's own.
    pub decimals: Option<usize>,
}

impl NumberFormat {
    /// Parse `0W`, `.D` or `0W.D`.
    pub fn parse(s: &str) -> Result<Self, String> {
        let bad = || {
            format!("`{s}` is not a number format; use 05 (zero padding), .2 (decimals) or 08.2")
        };
        let (w, d) = match s.split_once('.') {
            Some((w, d)) => (w, Some(d)),
            None => (s, None),
        };
        let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        let width = if w.is_empty() && d.is_some() {
            0
        } else if digits(w) && w.starts_with('0') && w.len() > 1 {
            w.parse::<usize>().map_err(|_| bad())?
        } else {
            return Err(bad());
        };
        let decimals = match d {
            Some(d) if digits(d) => Some(d.parse::<usize>().map_err(|_| bad())?),
            Some(_) => return Err(bad()),
            None => None,
        };
        if width > MAX_WIDTH {
            return Err(format!("`{s}` pads to more than {MAX_WIDTH} characters"));
        }
        if decimals.is_some_and(|d| d > MAX_DECIMALS) {
            return Err(format!("`{s}` asks for more than {MAX_DECIMALS} decimals"));
        }
        Ok(Self { width, decimals })
    }

    /// Format `value`; text that is not a number (`-12`, `3.50`) comes back unchanged.
    pub fn apply(&self, value: &str) -> String {
        let t = value.trim();
        let (neg, body) = match t.strip_prefix('-') {
            Some(b) => (true, b),
            None => (false, t.strip_prefix('+').unwrap_or(t)),
        };
        let (int, frac) = body.split_once('.').unwrap_or((body, ""));
        let all_digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if int.is_empty() || !all_digits(int) || !all_digits(frac) || body.ends_with('.') {
            return value.to_owned();
        }
        let mut int: Vec<u8> = int.bytes().collect();
        let mut frac: Vec<u8> = frac.bytes().collect();
        if let Some(d) = self.decimals {
            let up = frac.get(d).is_some_and(|&b| b >= b'5');
            frac.resize(d, b'0');
            if up {
                let mut carry = true;
                for b in frac.iter_mut().rev().chain(int.iter_mut().rev()) {
                    if *b == b'9' {
                        *b = b'0';
                    } else {
                        *b += 1;
                        carry = false;
                        break;
                    }
                }
                if carry {
                    int.insert(0, b'1');
                }
            }
        }
        let zero = int.iter().chain(&frac).all(|&b| b == b'0');
        let mut number = String::from_utf8_lossy(&int).into_owned();
        if !frac.is_empty() {
            number.push('.');
            number.push_str(&String::from_utf8_lossy(&frac));
        }
        let sign = if neg && !zero { "-" } else { "" };
        let pad = self.width.saturating_sub(sign.len() + number.len());
        format!("{sign}{}{number}", "0".repeat(pad))
    }
}

/// A parsed binding: what is between `{{` and `}}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// What the value is looked up by: a column, serial or variable name, or a date
    /// expression with its format (`now+1d:%Y`).
    pub key: String,
    pub number: Option<NumberFormat>,
    /// Text used when the value is empty.
    pub default: Option<String>,
    pub case: Option<Case>,
    /// Drop the line of the text the binding stands in when the value is empty.
    pub skip_line: bool,
}

impl Binding {
    /// Parse the inside of a `{{…}}`. `Err` explains what is wrong, for `doc.check`.
    ///
    /// A date binding (`now…`) keeps its strftime format, which may hold `:` and `|`; only
    /// known modifiers at its end are taken off.
    pub fn parse(inner: &str) -> Result<Self, String> {
        let inner = inner.trim();
        let mut b = Self {
            key: String::new(),
            number: None,
            default: None,
            case: None,
            skip_line: false,
        };
        let first = inner.split('|').next().unwrap_or(inner).trim();
        if crate::datetime::is_date_binding(first) {
            let mut head = inner;
            while let Some((h, seg)) = head.rsplit_once('|') {
                if !b.modifier(seg)? {
                    break;
                }
                head = h;
            }
            b.key = head.trim_end().to_owned();
            return Ok(b);
        }
        let (name, format) = match first.split_once(':') {
            Some((n, f)) => (n.trim(), Some(f.trim())),
            None => (first, None),
        };
        if name.is_empty() {
            return Err("the binding has no name".to_owned());
        }
        b.key = name.to_owned();
        b.number = format.map(NumberFormat::parse).transpose()?;
        for seg in inner.split('|').skip(1) {
            if !b.modifier(seg)? {
                return Err(format!(
                    "unknown modifier `{}`; the modifiers are {MODIFIERS}",
                    seg.trim()
                ));
            }
        }
        Ok(b)
    }

    /// Take one `|modifier`. `Ok(false)` when it is none of the known ones.
    fn modifier(&mut self, seg: &str) -> Result<bool, String> {
        let seg = seg.trim();
        let twice = |what: &str| Err(format!("`{what}` is given twice"));
        if let Some((k, text)) = seg.split_once('=') {
            if k.trim() != "default" {
                return Ok(false);
            }
            if self.default.is_some() {
                return twice("default");
            }
            self.default = Some(text.trim().to_owned());
            return Ok(true);
        }
        match seg {
            "upper" | "lower" => {
                if self.case.is_some() {
                    return Err("`upper` and `lower` can be given once, and not together".into());
                }
                self.case = Some(if seg == "upper" {
                    Case::Upper
                } else {
                    Case::Lower
                });
            }
            "skipline" => {
                if self.skip_line {
                    return twice("skipline");
                }
                self.skip_line = true;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The value as the label shows it: the default when it is empty, then the number
    /// format, then the case. The order the modifiers are written in does not matter.
    pub fn apply<'v>(&self, value: &'v str) -> Cow<'v, str> {
        let mut v: Cow<'v, str> = match &self.default {
            Some(d) if is_empty(value) => Cow::Owned(d.clone()),
            _ => Cow::Borrowed(value),
        };
        if let Some(n) = &self.number
            && !is_empty(&v)
        {
            v = Cow::Owned(n.apply(&v));
        }
        match self.case {
            Some(Case::Upper) => Cow::Owned(v.to_uppercase()),
            Some(Case::Lower) => Cow::Owned(v.to_lowercase()),
            None => v,
        }
    }
}

/// What "empty" means for `default`, `skipline` and `hide_when_empty`: nothing but white space.
pub fn is_empty(value: &str) -> bool {
    value.trim().is_empty()
}

/// The lookup key of a binding: `inner` itself when it has no valid modifiers.
pub fn key(inner: &str) -> String {
    Binding::parse(inner).map_or_else(|_| inner.trim().to_owned(), |b| b.key)
}

/// One `{{…}}` of a string: byte range and the trimmed inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token<'t> {
    pub start: usize,
    pub end: usize,
    pub inner: &'t str,
}

/// Every closed `{{…}}` of `text`, in order.
pub fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find("{{") {
        let start = at + open;
        let Some(close) = text[start + 2..].find("}}") else {
            break;
        };
        let end = start + 2 + close + 2;
        out.push(Token {
            start,
            end,
            inner: text[start + 2..end - 2].trim(),
        });
        at = end;
    }
    out
}

/// Add the binding names of `text` to `out`, as written (with their modifiers), once each.
pub fn names(text: &str, out: &mut Vec<String>) {
    for t in tokens(text) {
        if !t.inner.is_empty() && !out.iter().any(|n| n == t.inner) {
            out.push(t.inner.to_owned());
        }
    }
}

struct Resolved<'a> {
    text: Cow<'a, str>,
    skip_line: bool,
}

/// The value of one binding. A name that is a value as written wins, so a column called
/// `Price: EUR` or `a|b` keeps working; then the modifiers are parsed. `None` leaves the
/// binding as text: an unknown name or a modifier that does not parse.
fn resolve<'a, F>(inner: &str, lookup: &F) -> Option<Resolved<'a>>
where
    F: Fn(&str) -> Option<&'a str>,
{
    if let Some(v) = lookup(inner) {
        return Some(Resolved {
            text: Cow::Borrowed(v),
            skip_line: false,
        });
    }
    let b = Binding::parse(inner).ok()?;
    if b.key == inner {
        return None;
    }
    let v = lookup(&b.key)?;
    Some(Resolved {
        text: b.apply(v),
        skip_line: b.skip_line,
    })
}

/// Replace every `{{…}}` with its value; a binding that does not resolve stays as written.
/// Lines are not dropped: see [`interpolate`].
pub fn substitute<'a, F>(text: &str, lookup: F) -> String
where
    F: Fn(&str) -> Option<&'a str>,
{
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for t in tokens(text) {
        out.push_str(&text[at..t.start]);
        match resolve(t.inner, &lookup) {
            Some(r) => out.push_str(&r.text),
            None => out.push_str(&text[t.start..t.end]),
        }
        at = t.end;
    }
    out.push_str(&text[at..]);
    out
}

/// Which characters of `text` stay after `skipline`: one flag per `char`, or `None` when no
/// line is dropped. A line goes when it holds `skipline` bindings and all of them are empty;
/// its line break goes with it.
pub fn line_mask<'a, F>(text: &str, lookup: F) -> Option<Vec<bool>>
where
    F: Fn(&str) -> Option<&'a str>,
{
    if !text.contains("skipline") {
        return None;
    }
    let toks = tokens(text);
    let mut keep: Vec<bool> = Vec::new();
    let mut line_start = 0;
    for line in text.split('\n') {
        let line_end = line_start + line.len();
        let mut marked = 0;
        let mut empty = 0;
        for t in toks
            .iter()
            .filter(|t| t.start >= line_start && t.start < line_end)
        {
            if let Some(r) = resolve(t.inner, &lookup)
                && r.skip_line
            {
                marked += 1;
                empty += usize::from(is_empty(&r.text));
            }
        }
        keep.push(marked == 0 || empty < marked);
        line_start = line_end + 1;
    }
    if keep.iter().all(|k| *k) {
        return None;
    }
    let last_kept = keep.iter().rposition(|k| *k);
    let mut mask = Vec::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        mask.extend(std::iter::repeat_n(keep[i], line.chars().count()));
        if i + 1 < keep.len() {
            mask.push(keep[i] && last_kept.is_some_and(|l| l > i));
        }
    }
    Some(mask)
}

/// Fill the bindings of `text`: [`line_mask`] drops the `skipline` lines, [`substitute`]
/// fills the rest.
pub fn interpolate<'a, F>(text: &str, lookup: F) -> String
where
    F: Fn(&str) -> Option<&'a str>,
{
    if !text.contains("{{") {
        return text.to_owned();
    }
    match line_mask(text, &lookup) {
        Some(mask) => {
            let kept: String = text
                .chars()
                .zip(mask)
                .filter_map(|(c, k)| k.then_some(c))
                .collect();
            substitute(&kept, lookup)
        }
        None => substitute(text, lookup),
    }
}

/// The strings of an element that may hold bindings: text, code data, image asset key and
/// table cells.
pub fn bindable_strings(e: &Element) -> Vec<&str> {
    match &e.kind {
        ElementKind::Text(t) => vec![t.text.as_str()],
        ElementKind::Barcode(b) => vec![b.data.as_str()],
        ElementKind::Code2d(c) => vec![c.data.as_str()],
        ElementKind::Image(i) => vec![i.asset.as_str()],
        ElementKind::Table(t) => t.cells.iter().flatten().map(|c| c.text.as_str()).collect(),
        _ => Vec::new(),
    }
}

/// Whether `e` is left out of this label: `hide_when_empty` is set, the element has
/// bindings, and every one of them is empty (after its `default`). A binding that does not
/// resolve counts as not empty, so a wrong name stays visible.
pub fn hides_element<'a, F>(e: &Element, lookup: F) -> bool
where
    F: Fn(&str) -> Option<&'a str>,
{
    if !e.hide_when_empty {
        return false;
    }
    let mut any = false;
    for s in bindable_strings(e) {
        for t in tokens(s) {
            any = true;
            if !resolve(t.inner, &lookup).is_some_and(|r| is_empty(&r.text)) {
                return false;
            }
        }
    }
    any
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn values() -> BTreeMap<String, String> {
        [
            ("name", "Ada Lovelace"),
            ("qty", "7"),
            ("price", "3.14159"),
            ("empty", ""),
            ("blank", "  "),
            ("Price: EUR", "9"),
            ("a|b", "pipe"),
            ("now:%b", "Jan"),
            ("now:%H|%M", "08|05"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
    }

    fn fill(text: &str) -> String {
        let v = values();
        interpolate(text, |n| v.get(n).map(String::as_str))
    }

    #[test]
    fn plain_bindings_are_unchanged() {
        assert_eq!(
            fill("Hi {{name}}, {{ name }}!"),
            "Hi Ada Lovelace, Ada Lovelace!"
        );
        assert_eq!(fill("{{missing}} {{name"), "{{missing}} {{name");
        assert_eq!(fill("[{{empty}}]"), "[]");
        assert_eq!(fill("{{Price: EUR}} {{a|b}}"), "9 pipe");
        assert_eq!(fill("{{now:%H|%M}}"), "08|05");
        assert_eq!(fill("a\n{{empty}}\nb"), "a\n\nb");
    }

    #[test]
    fn number_formats() {
        let f = |s: &str, v: &str| NumberFormat::parse(s).map(|f| f.apply(v));
        assert_eq!(f("05", "42").unwrap(), "00042");
        assert_eq!(f("05", "-42").unwrap(), "-0042");
        assert_eq!(f("02", "12345").unwrap(), "12345");
        assert_eq!(f(".2", "3.14159").unwrap(), "3.14");
        assert_eq!(f(".2", "2.675").unwrap(), "2.68");
        assert_eq!(f(".2", "7").unwrap(), "7.00");
        assert_eq!(f(".0", "9.5").unwrap(), "10");
        assert_eq!(f(".1", "-0.04").unwrap(), "0.0");
        assert_eq!(f(".1", "99.95").unwrap(), "100.0");
        assert_eq!(f("08.2", "3.14159").unwrap(), "00003.14");
        assert_eq!(f("05", "A12").unwrap(), "A12");
        assert_eq!(f(".2", "1,5").unwrap(), "1,5");
        assert_eq!(f(".2", "1e3").unwrap(), "1e3");
        assert_eq!(f("03", " 5 ").unwrap(), "005");
        for bad in [
            "", "5", "0", "x", ".", "05.", ".x", "0999", ".99", "5.2", "-05",
        ] {
            assert!(NumberFormat::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn modifiers() {
        assert_eq!(fill("{{qty:03}}"), "007");
        assert_eq!(fill("{{price:.2}}"), "3.14");
        assert_eq!(
            fill("{{name|upper}} {{ name | lower }}"),
            "ADA LOVELACE ada lovelace"
        );
        assert_eq!(
            fill("{{empty|default=n/a}}{{blank | default = - }}"),
            "n/a-"
        );
        assert_eq!(fill("{{name|default=n/a}}"), "Ada Lovelace");
        // Default first, then the format, then the case, in any written order.
        assert_eq!(fill("{{empty:03|default=4}}"), "004");
        assert_eq!(fill("{{empty|upper|default=none}}"), "NONE");
        assert_eq!(fill("{{empty:.2}}"), "");
        assert_eq!(fill("{{now:%b|upper}}"), "JAN");
    }

    #[test]
    fn bad_modifiers_stay_as_text() {
        for s in [
            "{{name|title}}",
            "{{name|upper|upper}}",
            "{{name|upper|lower}}",
            "{{qty:5}}",
            "{{name|default=a|default=b}}",
            "{{missing|default=x}}",
            "{{|upper}}",
        ] {
            assert_eq!(fill(s), s);
        }
        assert!(Binding::parse("name|title").unwrap_err().contains("title"));
        assert!(
            Binding::parse("qty:abc")
                .unwrap_err()
                .contains("number format")
        );
        // A date format keeps what is no modifier.
        assert_eq!(Binding::parse("now:%H|%M").unwrap().key, "now:%H|%M");
        assert_eq!(
            Binding::parse("now+1d:%H:%M | upper").unwrap().key,
            "now+1d:%H:%M"
        );
        assert_eq!(key("qty:03|default=1"), "qty");
        assert_eq!(key("name|title"), "name|title");
    }

    #[test]
    fn skipline_drops_empty_lines() {
        assert_eq!(
            fill("{{name}}\n{{empty|skipline}}\nBudapest"),
            "Ada Lovelace\nBudapest"
        );
        assert_eq!(fill("{{name}}\nTel: {{blank|skipline}}"), "Ada Lovelace");
        assert_eq!(fill("{{empty|skipline}}\n{{name}}"), "Ada Lovelace");
        assert_eq!(fill("{{empty|skipline}}"), "");
        assert_eq!(fill("a\n{{empty|skipline}}\n{{empty|skipline}}"), "a");
        assert_eq!(fill("{{empty|skipline}}\n\nb"), "\nb");
        // Kept: a value, a default, another marked binding with a value.
        assert_eq!(fill("a\n{{qty|skipline}}\nb"), "a\n7\nb");
        assert_eq!(fill("a\n{{empty|skipline|default=-}}\nb"), "a\n-\nb");
        assert_eq!(
            fill("a\n{{empty|skipline}} {{qty|skipline}}\nb"),
            "a\n 7\nb"
        );
        // An unmarked binding does not hold the line.
        assert_eq!(fill("a\n{{name}} {{empty|skipline}}\nb"), "a\nb");
        // An unknown name is not empty.
        assert_eq!(fill("a\n{{missing|skipline}}"), "a\n{{missing|skipline}}");
    }

    #[test]
    fn names_and_tokens() {
        let mut out = Vec::new();
        names("{{a}} {{ b|upper }} {{a}} {{}} {{c", &mut out);
        assert_eq!(out, ["a", "b|upper"]);
        assert_eq!(tokens("x{{a}}é{{b}}").len(), 2);
    }
}
