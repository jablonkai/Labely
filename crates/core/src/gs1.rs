//! GS1 application identifiers (AIs): the AI table, parsing and validation of GS1 data, and
//! the element string that GS1-128, GS1 DataMatrix and GS1 QR encode (ADR-0056).
//!
//! The table is written from the rules of the GS1 General Specifications (section 3, the
//! application identifier definitions, and figure 7.8.5-2 for the predefined lengths), a
//! public standard. It covers the commonly used AIs; any other AI is accepted with a warning
//! and only its characters are checked.
//!
//! GS1 data is written as bracketed AIs, `(01)09501101530003(17)250101(10)LOT7`, or as a raw
//! element string whose variable-length fields end with ASCII GS (0x1D). In bracketed data
//! a literal bracket inside a value is written `\(` or `\)`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// ASCII group separator: the FNC1 field separator in raw element strings.
pub const GS: char = '\u{1d}';

/// Longest value of an AI that is not in the table.
const MAX_UNKNOWN_LEN: usize = 90;

/// Characters a part of an AI value may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chars {
    /// Digits only (`N` in the specification).
    Digits,
    /// GS1 AI encodable character set 82 (`X`).
    Text,
}

/// Extra rule on a part of an AI value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    None,
    /// The last digit is the GS1 mod-10 check digit of the others.
    CheckDigit,
    /// `YYMMDD`; `DD` may be `00` when only the month is known.
    Date,
    /// `YYMMDDHH`; a full date and an hour 00–23.
    DateHour,
    /// Empty, `MM` or `MMSS`: minutes and seconds.
    MinSec,
}

/// One part of an AI value: its characters, length and rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub chars: Chars,
    pub min: usize,
    pub max: usize,
    pub rule: Rule,
}

/// One application identifier of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiDef {
    /// The AI, or its first three digits when `decimals` is set (`310` for `3100`–`3105`).
    pub ai: &'static str,
    /// Highest decimal-point digit for AIs such as `310n`; `None` for a plain AI.
    pub decimals: Option<u8>,
    /// Suffix of the translation key of the title (`gs1-ai-<key>` in the studio).
    pub key: &'static str,
    /// English title.
    pub title: &'static str,
    /// The value, part by part. Only the last part may vary in length.
    pub parts: &'static [Part],
}

const fn n(len: usize) -> Part {
    Part {
        chars: Chars::Digits,
        min: len,
        max: len,
        rule: Rule::None,
    }
}

const fn n_var(max: usize) -> Part {
    Part {
        chars: Chars::Digits,
        min: 1,
        max,
        rule: Rule::None,
    }
}

const fn x(max: usize) -> Part {
    Part {
        chars: Chars::Text,
        min: 1,
        max,
        rule: Rule::None,
    }
}

const fn csum(len: usize) -> Part {
    Part {
        chars: Chars::Digits,
        min: len,
        max: len,
        rule: Rule::CheckDigit,
    }
}

const DATE: Part = Part {
    chars: Chars::Digits,
    min: 6,
    max: 6,
    rule: Rule::Date,
};
const DATE_HOUR: Part = Part {
    chars: Chars::Digits,
    min: 8,
    max: 8,
    rule: Rule::DateHour,
};
const MIN_SEC: Part = Part {
    chars: Chars::Digits,
    min: 0,
    max: 4,
    rule: Rule::MinSec,
};

const N6: &[Part] = &[n(6)];
const X20: &[Part] = &[x(20)];
const X30: &[Part] = &[x(30)];
const GLN: &[Part] = &[csum(13)];
const DATES: &[Part] = &[DATE];

const fn ai(
    ai: &'static str,
    key: &'static str,
    title: &'static str,
    parts: &'static [Part],
) -> AiDef {
    AiDef {
        ai,
        decimals: None,
        key,
        title,
        parts,
    }
}

/// An AI with a decimal-point digit: `ai` is the first three digits, the fourth is 0–`max`.
const fn dec(
    ai: &'static str,
    max: u8,
    key: &'static str,
    title: &'static str,
    parts: &'static [Part],
) -> AiDef {
    AiDef {
        ai,
        decimals: Some(max),
        key,
        title,
        parts,
    }
}

/// The AI table.
pub const TABLE: &[AiDef] = &[
    ai(
        "00",
        "sscc",
        "SSCC (Serial Shipping Container Code)",
        &[csum(18)],
    ),
    ai("01", "gtin", "GTIN (Global Trade Item Number)", &[csum(14)]),
    ai(
        "02",
        "content",
        "GTIN of contained trade items",
        &[csum(14)],
    ),
    ai("10", "batch", "Batch or lot number", X20),
    ai("11", "prod-date", "Production date", DATES),
    ai("12", "due-date", "Due date", DATES),
    ai("13", "pack-date", "Packaging date", DATES),
    ai("15", "best-before", "Best before date", DATES),
    ai("16", "sell-by", "Sell by date", DATES),
    ai("17", "expiry", "Expiration date", DATES),
    ai("20", "variant", "Internal product variant", &[n(2)]),
    ai("21", "serial", "Serial number", X20),
    ai("22", "cpv", "Consumer product variant", X20),
    ai("30", "var-count", "Variable count of items", &[n_var(8)]),
    ai("37", "count", "Count of trade items", &[n_var(8)]),
    ai(
        "240",
        "additional-id",
        "Additional product identification",
        X30,
    ),
    ai("241", "cust-part", "Customer part number", X30),
    ai("250", "secondary-serial", "Secondary serial number", X30),
    ai("251", "ref-source", "Reference to source entity", X30),
    dec("310", 5, "net-kg", "Net weight (kg)", N6),
    dec("311", 5, "length-m", "Length (m)", N6),
    dec("312", 5, "width-m", "Width (m)", N6),
    dec("313", 5, "depth-m", "Depth (m)", N6),
    dec("314", 5, "area-m2", "Area (m²)", N6),
    dec("315", 5, "net-l", "Net volume (l)", N6),
    dec("316", 5, "net-m3", "Net volume (m³)", N6),
    dec("320", 5, "net-lb", "Net weight (lb)", N6),
    dec("330", 5, "gross-kg", "Gross weight (kg)", N6),
    dec("331", 5, "log-length-m", "Length, logistics (m)", N6),
    dec("332", 5, "log-width-m", "Width, logistics (m)", N6),
    dec("333", 5, "log-depth-m", "Depth, logistics (m)", N6),
    dec("334", 5, "log-area-m2", "Area, logistics (m²)", N6),
    dec("335", 5, "log-l", "Gross volume (l)", N6),
    dec("336", 5, "log-m3", "Gross volume (m³)", N6),
    dec("337", 5, "kg-per-m2", "Kilograms per square metre", N6),
    dec("340", 5, "gross-lb", "Gross weight (lb)", N6),
    dec(
        "390",
        9,
        "amount",
        "Amount payable, local currency",
        &[n_var(15)],
    ),
    dec(
        "391",
        9,
        "amount-iso",
        "Amount payable, ISO currency",
        &[n(3), n_var(15)],
    ),
    dec(
        "392",
        9,
        "price",
        "Price of a variable measure item",
        &[n_var(15)],
    ),
    dec(
        "393",
        9,
        "price-iso",
        "Price of a variable measure item, ISO currency",
        &[n(3), n_var(15)],
    ),
    ai("400", "order", "Customer purchase order number", X30),
    ai("401", "ginc", "Consignment number (GINC)", X30),
    ai(
        "402",
        "gsin",
        "Shipment identification number (GSIN)",
        &[csum(17)],
    ),
    ai("403", "route", "Routing code", X30),
    ai("410", "ship-to", "Ship to GLN", GLN),
    ai("411", "bill-to", "Bill to GLN", GLN),
    ai("412", "purchase-from", "Purchased from GLN", GLN),
    ai("413", "ship-for", "Ship for GLN", GLN),
    ai("414", "location", "Physical location GLN", GLN),
    ai("415", "pay-to", "Invoicing party GLN", GLN),
    ai(
        "416",
        "prod-location",
        "Production or service location GLN",
        GLN,
    ),
    ai("417", "party", "Party GLN", GLN),
    ai("420", "ship-to-post", "Ship to postal code", X20),
    ai(
        "421",
        "ship-to-post-iso",
        "Ship to postal code with ISO country code",
        &[n(3), x(9)],
    ),
    ai("422", "origin", "Country of origin (ISO code)", &[n(3)]),
    ai(
        "8003",
        "grai",
        "Returnable asset identifier (GRAI)",
        &[csum(14), Part { min: 0, ..x(16) }],
    ),
    ai("8004", "giai", "Individual asset identifier (GIAI)", X30),
    ai(
        "8008",
        "prod-time",
        "Production date and time",
        &[DATE_HOUR, MIN_SEC],
    ),
    ai(
        "8020",
        "payment-ref",
        "Payment slip reference number",
        &[x(25)],
    ),
    ai("90", "mutual", "Mutually agreed information", X30),
    ai("91", "internal", "Company internal information", &[x(90)]),
    ai("92", "internal", "Company internal information", &[x(90)]),
    ai("93", "internal", "Company internal information", &[x(90)]),
    ai("94", "internal", "Company internal information", &[x(90)]),
    ai("95", "internal", "Company internal information", &[x(90)]),
    ai("96", "internal", "Company internal information", &[x(90)]),
    ai("97", "internal", "Company internal information", &[x(90)]),
    ai("98", "internal", "Company internal information", &[x(90)]),
    ai("99", "internal", "Company internal information", &[x(90)]),
];

/// AIs with a predefined length (prefix, total length including the AI), from the GS1
/// General Specifications. Every other AI needs a separator when another AI follows it,
/// even when its own format is fixed.
const PREDEFINED: &[(&str, usize)] = &[
    ("00", 20),
    ("01", 16),
    ("02", 16),
    ("03", 16),
    ("04", 18),
    ("11", 8),
    ("12", 8),
    ("13", 8),
    ("14", 8),
    ("15", 8),
    ("16", 8),
    ("17", 8),
    ("18", 8),
    ("19", 8),
    ("20", 4),
    ("31", 10),
    ("32", 10),
    ("33", 10),
    ("34", 10),
    ("35", 10),
    ("36", 10),
    ("41", 16),
];

/// Number of digits of an AI by its first two digits, for splitting raw data at an AI that
/// is not in [`TABLE`].
fn ai_digits(prefix: &str) -> Option<usize> {
    let p: u8 = prefix.parse().ok()?;
    Some(match p {
        0..=4 | 10..=22 | 30 | 37 | 90..=99 => 2,
        23..=25 | 40..=42 | 71 => 3,
        31..=36 | 39 | 43 | 70 | 72 | 80..=82 => 4,
        _ => return None,
    })
}

/// Total length (AI included) of an AI with a predefined length.
pub fn predefined_len(ai: &str) -> Option<usize> {
    PREDEFINED
        .iter()
        .find(|(p, _)| ai.starts_with(p))
        .map(|(_, n)| *n)
}

/// The table entry for an AI such as `01` or `3103`.
pub fn lookup(ai: &str) -> Option<&'static AiDef> {
    TABLE.iter().find(|d| match d.decimals {
        None => d.ai == ai,
        Some(max) => {
            ai.len() == d.ai.len() + 1
                && ai.starts_with(d.ai)
                && ai
                    .bytes()
                    .last()
                    .is_some_and(|b| b.is_ascii_digit() && b - b'0' <= max)
        }
    })
}

/// Every AI the table defines, decimal AIs with their `n` (`310n`).
pub fn ai_names() -> impl Iterator<Item = (String, &'static AiDef)> {
    TABLE.iter().map(|d| {
        let name = if d.decimals.is_some() {
            format!("{}n", d.ai)
        } else {
            d.ai.to_owned()
        };
        (name, d)
    })
}

/// One AI and its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Field {
    /// Application identifier, 2 to 4 digits, e.g. `01` or `3103`.
    pub ai: String,
    /// The value without the AI.
    pub value: String,
}

/// What a [`Problem`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// The data is not GS1 syntax (brackets, AI digits, empty data).
    Syntax,
    /// The AI is not in the table; only its characters were checked. A warning.
    UnknownAi,
    /// The value is too short or too long; `expected` is the length or range.
    Length,
    /// The value must be digits only.
    Digits,
    /// The value has a character outside the GS1 character set 82.
    Charset,
    /// The check digit is wrong; `expected` is the right digit.
    CheckDigit,
    /// The date (or time) is not valid; `expected` is the format, e.g. `YYMMDD`.
    Date,
}

/// A problem in GS1 data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Problem {
    /// The AI the problem is in; absent for syntax problems outside any AI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai: Option<String>,
    pub kind: ProblemKind,
    /// The length, digit or format that is expected, where the kind has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    /// English sentence naming the AI and the rule.
    pub message: String,
}

impl Problem {
    fn syntax(message: impl Into<String>) -> Self {
        Self {
            ai: None,
            kind: ProblemKind::Syntax,
            expected: None,
            message: message.into(),
        }
    }

    fn at(ai: &str, kind: ProblemKind, expected: Option<String>, message: String) -> Self {
        Self {
            ai: Some(ai.to_owned()),
            kind,
            expected,
            message,
        }
    }

    /// Whether the data cannot be encoded. Only [`ProblemKind::UnknownAi`] is a warning.
    pub fn is_error(&self) -> bool {
        self.kind != ProblemKind::UnknownAi
    }
}

/// In the GS1 AI encodable character set 82.
pub fn in_charset(c: char) -> bool {
    matches!(c, '!' | '"' | '%'..='?' | 'A'..='Z' | '_' | 'a'..='z')
}

/// GS1 mod-10 check digit of the digits before it: weights 3, 1, 3, … from the right.
pub fn check_digit(body: &str) -> Option<u32> {
    let mut sum = 0;
    for (i, c) in body.chars().rev().enumerate() {
        let d = c.to_digit(10)?;
        sum += if i % 2 == 0 { d * 3 } else { d };
    }
    Some((10 - sum % 10) % 10)
}

/// Split GS1 data into fields. Only the syntax is checked here; see [`validate`].
pub fn parse(data: &str) -> Result<Vec<Field>, Problem> {
    let data = data.trim();
    if data.is_empty() {
        return Err(Problem::syntax("no data"));
    }
    if data.starts_with('(') {
        parse_bracketed(data)
    } else if data.contains(['(', ')']) {
        Err(Problem::syntax(
            "GS1 data must start with an AI in brackets, e.g. (01)",
        ))
    } else {
        parse_raw(data)
    }
}

fn parse_bracketed(data: &str) -> Result<Vec<Field>, Problem> {
    let mut fields = Vec::new();
    let mut chars = data.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '(' {
            return Err(Problem::syntax("unbalanced bracket in GS1 data"));
        }
        let mut ai = String::new();
        loop {
            match chars.next() {
                Some(')') => break,
                Some(c) => ai.push(c),
                None => return Err(Problem::syntax("unclosed bracket in GS1 data")),
            }
        }
        if !(2..=4).contains(&ai.len()) || !ai.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Problem::syntax(format!(
                "`({ai})` is not a GS1 application identifier"
            )));
        }
        let mut value = String::new();
        while let Some(&c) = chars.peek() {
            match c {
                '(' => break,
                ')' => return Err(Problem::syntax("unbalanced bracket in GS1 data")),
                '\\' => {
                    chars.next();
                    match chars.peek() {
                        Some(&b @ ('(' | ')')) => {
                            value.push(b);
                            chars.next();
                        }
                        _ => value.push('\\'),
                    }
                }
                c => {
                    value.push(c);
                    chars.next();
                }
            }
        }
        // An empty value is a length problem of its field (see `validate`), so the studio's
        // field list keeps working while a value is typed.
        fields.push(Field { ai, value });
    }
    Ok(fields)
}

fn parse_raw(data: &str) -> Result<Vec<Field>, Problem> {
    let chars: Vec<char> = data.chars().collect();
    let mut fields = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars.get(i) == Some(&GS) {
            i += 1;
            continue;
        }
        let digits = |n: usize| -> Option<String> {
            let s: String = chars.get(i..i + n)?.iter().collect();
            s.bytes().all(|b| b.is_ascii_digit()).then_some(s)
        };
        let known = (2..=4).filter_map(digits).find(|a| lookup(a).is_some());
        let ai = match known {
            Some(ai) => ai,
            None => {
                let len = digits(2).as_deref().and_then(ai_digits);
                match len.and_then(digits) {
                    Some(ai) => ai,
                    None => {
                        let rest: String = chars[i..].iter().take(8).collect();
                        return Err(Problem::syntax(format!(
                            "no GS1 application identifier at `{rest}`"
                        )));
                    }
                }
            }
        };
        i += ai.len();
        let end = match predefined_len(&ai) {
            Some(total) => (i + total - ai.len()).min(chars.len()),
            None => chars[i..]
                .iter()
                .position(|c| *c == GS)
                .map_or(chars.len(), |p| i + p),
        };
        let value: String = chars[i..end].iter().collect();
        fields.push(Field { ai, value });
        i = end;
    }
    if fields.is_empty() {
        return Err(Problem::syntax("no data"));
    }
    Ok(fields)
}

fn range(min: usize, max: usize) -> String {
    if min == max {
        min.to_string()
    } else {
        format!("{min}–{max}")
    }
}

/// Check one field against the table. `None` when it is valid; a value holding an unfilled
/// `{{binding}}` is not checked.
pub fn validate(f: &Field) -> Option<Problem> {
    let ai = f.ai.as_str();
    let value = f.value.as_str();
    if value.contains("{{") {
        return None;
    }
    let len = value.chars().count();
    if len == 0 {
        return Some(Problem::at(
            ai,
            ProblemKind::Length,
            Some(match (lookup(ai), predefined_len(ai)) {
                (Some(d), _) => {
                    let min: usize = d.parts.iter().map(|p| p.min).sum();
                    let max: usize = d.parts.iter().map(|p| p.max).sum();
                    range(min, max)
                }
                (None, Some(total)) => total.saturating_sub(ai.len()).to_string(),
                (None, None) => range(1, MAX_UNKNOWN_LEN),
            }),
            format!("AI ({ai}) has no value"),
        ));
    }
    let Some(def) = lookup(ai) else {
        if let Some(total) = predefined_len(ai)
            && ai.len() + len != total
        {
            let want = total.saturating_sub(ai.len());
            return Some(Problem::at(
                ai,
                ProblemKind::Length,
                Some(want.to_string()),
                format!("AI ({ai}) needs {want} characters, got {len}"),
            ));
        }
        if len > MAX_UNKNOWN_LEN {
            return Some(Problem::at(
                ai,
                ProblemKind::Length,
                Some(range(1, MAX_UNKNOWN_LEN)),
                format!("AI ({ai}) allows at most {MAX_UNKNOWN_LEN} characters, got {len}"),
            ));
        }
        if let Some(c) = value.chars().find(|c| !in_charset(*c)) {
            return Some(charset(ai, c));
        }
        return Some(Problem::at(
            ai,
            ProblemKind::UnknownAi,
            None,
            format!("AI ({ai}) is not in Labely's AI table; only its characters were checked"),
        ));
    };
    let min: usize = def.parts.iter().map(|p| p.min).sum();
    let max: usize = def.parts.iter().map(|p| p.max).sum();
    if len < min || len > max {
        return Some(Problem::at(
            ai,
            ProblemKind::Length,
            Some(range(min, max)),
            format!("AI ({ai}) needs {} characters, got {len}", range(min, max)),
        ));
    }
    let chars: Vec<char> = value.chars().collect();
    let mut at = 0;
    for (i, part) in def.parts.iter().enumerate() {
        let take = if i + 1 == def.parts.len() {
            chars.len() - at
        } else {
            part.max
        };
        let s: String = chars[at..at + take].iter().collect();
        at += take;
        if let Some(p) = check_part(ai, part, &s) {
            return Some(p);
        }
    }
    None
}

fn charset(ai: &str, c: char) -> Problem {
    Problem::at(
        ai,
        ProblemKind::Charset,
        None,
        format!("AI ({ai}) contains `{c}`, which is outside the GS1 character set"),
    )
}

fn check_part(ai: &str, part: &Part, s: &str) -> Option<Problem> {
    match part.chars {
        Chars::Digits => {
            if let Some(c) = s.chars().find(|c| !c.is_ascii_digit()) {
                return Some(Problem::at(
                    ai,
                    ProblemKind::Digits,
                    None,
                    format!("AI ({ai}) takes digits only, got `{c}`"),
                ));
            }
        }
        Chars::Text => {
            if let Some(c) = s.chars().find(|c| !in_charset(*c)) {
                return Some(charset(ai, c));
            }
        }
    }
    let date = |format: &str| {
        Problem::at(
            ai,
            ProblemKind::Date,
            Some(format.to_owned()),
            format!("AI ({ai}) `{s}` is not a valid {format} value"),
        )
    };
    match part.rule {
        Rule::None => None,
        Rule::CheckDigit => {
            let (body, last) = s.split_at(s.len().saturating_sub(1));
            let want = check_digit(body)?;
            let got = last.chars().next().and_then(|c| c.to_digit(10))?;
            (want != got).then(|| {
                Problem::at(
                    ai,
                    ProblemKind::CheckDigit,
                    Some(want.to_string()),
                    format!("AI ({ai}) check digit should be {want}, not {got}"),
                )
            })
        }
        Rule::Date => (!valid_date(s, true)).then(|| date("YYMMDD")),
        Rule::DateHour => {
            let (d, h) = s.split_at(6.min(s.len()));
            let hour_ok = h.parse::<u8>().is_ok_and(|h| h < 24);
            (!(valid_date(d, false) && hour_ok)).then(|| date("YYMMDDHH"))
        }
        Rule::MinSec => {
            let ok = match s.len() {
                0 => true,
                2 | 4 => s
                    .as_bytes()
                    .chunks(2)
                    .all(|c| c.first().is_some_and(|d| *d < b'6')),
                _ => false,
            };
            (!ok).then(|| date("MMSS"))
        }
    }
}

/// `YYMMDD` with a real month and day; `DD` = `00` is allowed when `day_zero`.
fn valid_date(s: &str, day_zero: bool) -> bool {
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let num = |r: std::ops::Range<usize>| s.get(r).and_then(|v| v.parse::<u32>().ok());
    let (Some(yy), Some(mm), Some(dd)) = (num(0..2), num(2..4), num(4..6)) else {
        return false;
    };
    if !(1..=12).contains(&mm) {
        return false;
    }
    if dd == 0 {
        return day_zero;
    }
    // Two-digit years: the leap rule of 2000–2099 holds for every year GS1 can mean here.
    let leap = yy % 4 == 0;
    let days = match mm {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    dd <= days
}

/// Every problem of GS1 data: a syntax problem alone, or one per field that breaks a rule.
pub fn check(data: &str) -> Vec<Problem> {
    match parse(data) {
        Ok(fields) => fields.iter().filter_map(validate).collect(),
        Err(p) => vec![p],
    }
}

/// Bracketed GS1 data from fields: `(01)09501101530003(10)LOT7`. Brackets inside values
/// are escaped.
pub fn build(fields: &[Field]) -> String {
    let mut out = String::new();
    for f in fields {
        out.push('(');
        out.push_str(f.ai.trim());
        out.push(')');
        for c in f.value.chars() {
            if matches!(c, '(' | ')') {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out
}

/// The element string of GS1 data for an encoder: each AI and its value, with `sep` after
/// every value whose AI has no predefined length and is followed by another AI. No leading
/// FNC1: the encoder adds the symbology's own. Fails on the first error.
pub fn element_string(data: &str, sep: char) -> Result<String, Problem> {
    let fields = parse(data)?;
    if let Some(p) = fields.iter().filter_map(validate).find(Problem::is_error) {
        return Err(p);
    }
    let mut out = String::with_capacity(data.len() + 4);
    let last = fields.len().saturating_sub(1);
    for (i, f) in fields.iter().enumerate() {
        out.push_str(&f.ai);
        out.push_str(&f.value);
        if i < last && predefined_len(&f.ai).is_none() {
            out.push(sep);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(data: &str) -> Vec<(Option<String>, ProblemKind)> {
        check(data).into_iter().map(|p| (p.ai, p.kind)).collect()
    }

    fn one(ai: &str, kind: ProblemKind) -> Vec<(Option<String>, ProblemKind)> {
        vec![(Some(ai.to_owned()), kind)]
    }

    #[test]
    fn table_is_well_formed() {
        let mut seen = std::collections::BTreeSet::new();
        for d in TABLE {
            assert!(d.ai.bytes().all(|b| b.is_ascii_digit()), "{}", d.ai);
            let len = d.ai.len() + usize::from(d.decimals.is_some());
            assert!((2..=4).contains(&len), "{}", d.ai);
            assert!(seen.insert(d.ai), "duplicate {}", d.ai);
            assert!(!d.parts.is_empty() && !d.title.is_empty() && !d.key.is_empty());
            // Only the last part may vary in length.
            for p in &d.parts[..d.parts.len() - 1] {
                assert_eq!(p.min, p.max, "{}", d.ai);
            }
            // Predefined-length AIs have exactly that length.
            let probe = if d.decimals.is_some() {
                format!("{}0", d.ai)
            } else {
                d.ai.to_owned()
            };
            if let Some(total) = predefined_len(&probe) {
                let max: usize = d.parts.iter().map(|p| p.max).sum();
                let min: usize = d.parts.iter().map(|p| p.min).sum();
                assert_eq!(
                    (min, max),
                    (total - probe.len(), total - probe.len()),
                    "{}",
                    d.ai
                );
            }
            // The raw parser can tell its length.
            assert_eq!(ai_digits(&probe[..2]), Some(probe.len()), "{}", d.ai);
        }
    }

    #[test]
    fn lookup_handles_decimal_ais() {
        assert_eq!(lookup("3103").map(|d| d.key), Some("net-kg"));
        assert_eq!(lookup("3105").map(|d| d.key), Some("net-kg"));
        assert!(lookup("3106").is_none());
        assert!(lookup("310").is_none());
        assert_eq!(lookup("3929").map(|d| d.key), Some("price"));
        assert_eq!(lookup("01").map(|d| d.key), Some("gtin"));
        assert!(lookup("7003").is_none());
    }

    #[test]
    fn valid_data_has_no_problems() {
        for data in [
            "(01)09501101530003(17)250101(10)LOT7",
            "(00)106141411234567897",
            "(01)09501101530003(3103)001250(15)251200",
            "(02)09501101530003(37)12",
            "(414)9501101530003(8004)ABC-123",
            "(8008)25010112(8003)09501101530003ABC",
            "(8008)2501011230",
            "(3912)978123(421)348H-1061",
            "(17)240229",
            "(10)A\\(B\\)",
            "(91)internal-01(92)x",
            "010950110153000317250101",
            "10ABC\u{1d}21X",
            "(01){{gtin}}(10){{lot}}",
        ] {
            assert_eq!(check(data), vec![], "{data}");
        }
    }

    #[test]
    fn rules_name_the_ai() {
        assert_eq!(
            kinds("(01)09501101530004"),
            one("01", ProblemKind::CheckDigit)
        );
        assert_eq!(kinds("(01)0950110153000"), one("01", ProblemKind::Length));
        assert_eq!(kinds("(01)0950110153000A"), one("01", ProblemKind::Digits));
        assert_eq!(kinds("(10)LOT 7"), one("10", ProblemKind::Charset));
        assert_eq!(
            kinds("(10)ABCDEFGHIJKLMNOPQRSTU"),
            one("10", ProblemKind::Length)
        );
        assert_eq!(kinds("(17)251301"), one("17", ProblemKind::Date));
        assert_eq!(kinds("(17)250230"), one("17", ProblemKind::Date));
        assert_eq!(kinds("(17)230229"), one("17", ProblemKind::Date));
        assert_eq!(kinds("(17)250100"), vec![]);
        assert_eq!(kinds("(8008)25010024"), one("8008", ProblemKind::Date));
        assert_eq!(kinds("(8008)250101127"), one("8008", ProblemKind::Date));
        assert_eq!(kinds("(3106)001250"), one("3106", ProblemKind::UnknownAi));
        assert_eq!(
            kinds("(7003)2501011230"),
            one("7003", ProblemKind::UnknownAi)
        );
        assert_eq!(kinds("(14)12"), one("14", ProblemKind::Length));
        assert_eq!(
            kinds("(410)9501101530009"),
            one("410", ProblemKind::CheckDigit)
        );
        assert!(!check("(7003)x")[0].is_error());
        let p = &check("(01)09501101530004")[0];
        assert_eq!(p.expected.as_deref(), Some("3"));
        assert_eq!(p.message, "AI (01) check digit should be 3, not 4");
    }

    #[test]
    fn syntax_problems() {
        for data in [
            "", "(1A)x", "(10", "(10)", "x(10)y", "(10)a)b", "(10)a(", "99",
        ] {
            let p = check(data);
            assert_eq!(p.len(), 1, "{data}");
            assert!(p[0].is_error(), "{data}");
        }
        assert_eq!(check("(10)")[0].ai.as_deref(), Some("10"));
        assert_eq!(check("(10)")[0].kind, ProblemKind::Length);
        assert_eq!(parse("(10)(21)x").map(|f| f.len()), Ok(2));
    }

    #[test]
    fn raw_data_splits_at_known_and_unknown_ais() {
        let f = parse("0109501101530003\u{1d}3103001250").map_err(|p| p.message);
        assert_eq!(
            f,
            Ok(vec![
                Field {
                    ai: "01".into(),
                    value: "09501101530003".into()
                },
                Field {
                    ai: "3103".into(),
                    value: "001250".into()
                },
            ])
        );
        let f = parse("7003250101123010ABC").map_err(|p| p.message);
        assert_eq!(f.map(|v| v.len()), Ok(1));
    }

    #[test]
    fn element_strings_put_separators_after_variable_fields() {
        let s = |d: &str| element_string(d, '|').map_err(|p| p.message);
        assert_eq!(
            s("(01)09501101530003(17)250101"),
            Ok("010950110153000317250101".into())
        );
        assert_eq!(s("(10)ABC(21)XYZ"), Ok("10ABC|21XYZ".into()));
        assert_eq!(
            s("(01)09501101530003(10)LOT7"),
            Ok("010950110153000310LOT7".into())
        );
        // 402 has a fixed format but no predefined length, so it needs a separator.
        assert_eq!(
            s("(402)12345678901234560(10)A"),
            Ok("40212345678901234560|10A".into())
        );
        assert_eq!(s("10ABC\u{1d}21X"), Ok("10ABC|21X".into()));
        assert_eq!(s("(10)A\\(B"), Ok("10A(B".into()));
        assert!(s("(01)09501101530004").is_err());
        // An unknown AI is a warning: it still encodes.
        assert_eq!(s("(7003)2501011230"), Ok("70032501011230".into()));
    }

    #[test]
    fn build_round_trips_through_parse() {
        let fields = vec![
            Field {
                ai: "01".into(),
                value: "09501101530003".into(),
            },
            Field {
                ai: "10".into(),
                value: "A(1)".into(),
            },
        ];
        let data = build(&fields);
        assert_eq!(data, "(01)09501101530003(10)A\\(1\\)");
        assert_eq!(parse(&data).map_err(|p| p.message), Ok(fields));
    }
}
