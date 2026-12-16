//! Barcode encoding (rxing) and decoding of rendered bitmaps.

use std::collections::BTreeSet;

use labely_core::document::{EccLevel, Symbology1d, Symbology2d};
use labely_core::gs1;
use labely_core::raster::Bitmap1;
use labely_core::services::DecodedCode;
use rxing::common::{BitMatrix, HybridBinarizer};
use rxing::multi::{GenericMultipleBarcodeReader, MultipleBarcodeReader};
use rxing::{
    BarcodeFormat, BinaryBitmap, DecodeHints, EncodeHints, Luma8LuminanceSource, MultiFormatWriter,
    MultiUseMultiFormatReader, Writer,
};

/// White border added around a bitmap before decoding, in dots.
const QUIET_ZONE: u32 = 40;

/// A module grid; `true` is a dark module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Modules {
    pub width: u32,
    pub height: u32,
    pub dark: Vec<bool>,
}

impl Modules {
    pub fn get(&self, x: u32, y: u32) -> bool {
        self.dark[(y * self.width + x) as usize]
    }
}

fn format_1d(s: Symbology1d) -> BarcodeFormat {
    match s {
        Symbology1d::Code128
        | Symbology1d::Code128A
        | Symbology1d::Code128B
        | Symbology1d::Code128C
        | Symbology1d::Gs1128 => BarcodeFormat::CODE_128,
        Symbology1d::Code39 => BarcodeFormat::CODE_39,
        Symbology1d::Code93 => BarcodeFormat::CODE_93,
        Symbology1d::Ean13 => BarcodeFormat::EAN_13,
        Symbology1d::Ean8 => BarcodeFormat::EAN_8,
        Symbology1d::UpcA => BarcodeFormat::UPC_A,
        Symbology1d::UpcE => BarcodeFormat::UPC_E,
        Symbology1d::Itf | Symbology1d::Itf14 => BarcodeFormat::ITF,
        Symbology1d::Codabar => BarcodeFormat::CODABAR,
        // Drawn by `msi_modules`; never passed to rxing.
        Symbology1d::Msi | Symbology1d::Msi1010 | Symbology1d::MsiPlain => BarcodeFormat::TELEPEN,
    }
}

fn format_2d(s: Symbology2d) -> BarcodeFormat {
    match s {
        Symbology2d::Qr | Symbology2d::Gs1Qr => BarcodeFormat::QR_CODE,
        Symbology2d::DataMatrix | Symbology2d::Gs1DataMatrix => BarcodeFormat::DATA_MATRIX,
        Symbology2d::Pdf417 => BarcodeFormat::PDF_417,
        Symbology2d::Aztec => BarcodeFormat::AZTEC,
    }
}

/// Our JSON name for a decoded rxing format.
fn format_name(f: &BarcodeFormat) -> String {
    match f {
        BarcodeFormat::CODE_128 => "code128",
        BarcodeFormat::CODE_39 => "code39",
        BarcodeFormat::CODE_93 => "code93",
        BarcodeFormat::EAN_13 => "ean13",
        BarcodeFormat::EAN_8 => "ean8",
        BarcodeFormat::UPC_A => "upc_a",
        BarcodeFormat::UPC_E => "upc_e",
        BarcodeFormat::ITF => "itf",
        BarcodeFormat::CODABAR => "codabar",
        BarcodeFormat::QR_CODE => "qr",
        BarcodeFormat::DATA_MATRIX => "data_matrix",
        BarcodeFormat::PDF_417 => "pdf417",
        BarcodeFormat::AZTEC => "aztec",
        other => return other.to_string().to_lowercase(),
    }
    .to_owned()
}

fn encode(data: &str, format: &BarcodeFormat, hints: &EncodeHints) -> Result<BitMatrix, String> {
    if data.is_empty() {
        return Err("no data".to_owned());
    }
    // 1×1 requested size yields the minimal matrix: one pixel per module.
    MultiFormatWriter
        .encode_with_hints(data, format, 1, 1, hints)
        .map_err(|e| e.to_string())
}

/// Encode a 1D code as a single row of modules, quiet zones trimmed.
pub(crate) fn encode_1d(data: &str, sym: Symbology1d) -> Result<Vec<bool>, String> {
    let hints = EncodeHints {
        Margin: Some("0".to_owned()),
        ForceCodeSet: match sym {
            Symbology1d::Code128A => Some("A".to_owned()),
            Symbology1d::Code128B => Some("B".to_owned()),
            Symbology1d::Code128C => Some("C".to_owned()),
            _ => None,
        },
        ..Default::default()
    };
    let owned;
    let data = match sym {
        Symbology1d::Gs1128 => {
            owned = gs1_element_string(data)?;
            owned.as_str()
        }
        Symbology1d::Itf14 => {
            owned = itf14_digits(data)?;
            owned.as_str()
        }
        Symbology1d::Msi | Symbology1d::Msi1010 | Symbology1d::MsiPlain => {
            return Ok(msi_modules(&msi_digits(data, sym)?));
        }
        _ => data,
    };
    let m = encode(data, &format_1d(sym), &hints)?;
    let row: Vec<bool> = (0..m.width()).map(|x| m.get(x, 0)).collect();
    let first = row.iter().position(|b| *b);
    let last = row.iter().rposition(|b| *b);
    match (first, last) {
        (Some(a), Some(b)) => Ok(row[a..=b].to_vec()),
        _ => Err("encoder produced an empty symbol".to_owned()),
    }
}

/// The text [`decode`] reads from the symbol `encode_1d(data, sym)` draws.
///
/// It differs from `data` where the encoder completes or rewrites it: EAN-13, EAN-8, UPC-A
/// and UPC-E gain their check digit when `data` leaves it out, and GS1-128 loses the AI
/// brackets and field separators (the decoder skips FNC1). Other data is returned as written.
pub(crate) fn encoded_text(data: &str, sym: Symbology1d) -> String {
    let payload_len = match sym {
        Symbology1d::Ean13 => 12,
        Symbology1d::Ean8 | Symbology1d::UpcE => 7,
        Symbology1d::UpcA => 11,
        Symbology1d::Gs1128 => {
            return match gs1_element_string(data) {
                Ok(s) => s.chars().filter(|c| *c != FNC1).collect(),
                Err(_) => data.to_owned(),
            };
        }
        Symbology1d::Itf14 => return itf14_digits(data).unwrap_or_else(|_| data.to_owned()),
        Symbology1d::Msi | Symbology1d::Msi1010 | Symbology1d::MsiPlain => {
            return msi_digits(data, sym).unwrap_or_else(|_| data.to_owned());
        }
        _ => return data.to_owned(),
    };
    if data.len() != payload_len || !data.bytes().all(|b| b.is_ascii_digit()) {
        return data.to_owned();
    }
    let check = if sym == Symbology1d::UpcE {
        upc_e_to_upc_a(data).map(|a| upc_ean_check_digit(&a))
    } else {
        Some(upc_ean_check_digit(data))
    };
    match check {
        Some(c) => format!("{data}{c}"),
        None => data.to_owned(),
    }
}

/// GS1 mod-10 check digit of an all-digit payload: weights 3, 1, 3, … from the right.
fn upc_ean_check_digit(digits: &str) -> char {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    char::from(b'0' + ((10 - sum % 10) % 10) as u8)
}

/// Expand a 7-digit UPC-E payload (number system and six digits) to the 11-digit UPC-A
/// payload its check digit is computed from. `None` for a number system other than 0 or 1.
fn upc_e_to_upc_a(data: &str) -> Option<String> {
    let (ns, d) = data.split_at_checked(1)?;
    if d.len() != 6 || !matches!(ns, "0" | "1") {
        return None;
    }
    let body = match &d[5..] {
        last @ ("0" | "1" | "2") => format!("{}{last}0000{}", &d[..2], &d[2..5]),
        "3" => format!("{}00000{}", &d[..3], &d[3..5]),
        "4" => format!("{}00000{}", &d[..4], &d[4..5]),
        last => format!("{}0000{last}", &d[..5]),
    };
    Some(format!("{ns}{body}"))
}

/// rxing's escape for the FNC1 function character in Code 128 data.
const FNC1: char = '\u{f1}';

/// The Code 128 element string of GS1 data: a leading FNC1, then each AI and its value,
/// with FNC1 after variable-length values that are followed by another AI. The parser and
/// the rules are the shared GS1 path in `labely_core::gs1` (ADR-0056).
pub(crate) fn gs1_element_string(data: &str) -> Result<String, String> {
    let s = gs1::element_string(data, FNC1).map_err(|p| p.message)?;
    Ok(format!("{FNC1}{s}"))
}

/// ITF-14 data with its check digit: 13 digits gain it, 14 digits must end in it.
fn itf14_digits(data: &str) -> Result<String, String> {
    if !data.bytes().all(|b| b.is_ascii_digit()) || !matches!(data.len(), 13 | 14) {
        return Err("ITF-14 needs 13 digits, or 14 with the check digit".to_owned());
    }
    let body = data.get(..13).unwrap_or_default();
    let check = gs1::check_digit(body).ok_or("ITF-14 needs digits")?;
    let want = char::from(b'0' + check as u8);
    match data.chars().nth(13) {
        Some(got) if got != want => Err(format!("ITF-14 check digit should be {want}, not {got}")),
        _ => Ok(format!("{body}{want}")),
    }
}

/// MSI mod-10 check digit (the Luhn scheme): from the right, every other digit doubled.
fn msi_check_digit(digits: &str) -> u32 {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let d = u32::from(b - b'0');
            if i % 2 == 0 {
                let x = d * 2;
                x / 10 + x % 10
            } else {
                d
            }
        })
        .sum();
    (10 - sum % 10) % 10
}

/// MSI data with the check digits of `sym` appended.
fn msi_digits(data: &str, sym: Symbology1d) -> Result<String, String> {
    if data.is_empty() || !data.bytes().all(|b| b.is_ascii_digit()) {
        return Err("MSI takes digits only".to_owned());
    }
    let mut out = data.to_owned();
    let checks = match sym {
        Symbology1d::Msi => 1,
        Symbology1d::Msi1010 => 2,
        _ => 0,
    };
    for _ in 0..checks {
        let c = msi_check_digit(&out);
        out.push(char::from(b'0' + c as u8));
    }
    Ok(out)
}

/// MSI (Modified Plessey) modules. Each digit is four bits, most significant first; a 0 bit
/// is a narrow bar and a wide space (`100`), a 1 bit a wide bar and a narrow space (`110`).
/// Start is `110`, stop `1001`. Wide is two modules.
fn msi_modules(digits: &str) -> Vec<bool> {
    let mut m = vec![true, true, false];
    for b in digits.bytes() {
        let d = b - b'0';
        for bit in (0..4).rev() {
            let one = (d >> bit) & 1 == 1;
            m.extend([true, one, false]);
        }
    }
    m.extend([true, false, false, true]);
    m
}

/// Encode a 2D code as a module grid without quiet zone.
pub(crate) fn encode_2d(data: &str, sym: Symbology2d, ecc: EccLevel) -> Result<Modules, String> {
    let mut hints = EncodeHints {
        Margin: Some("0".to_owned()),
        ..Default::default()
    };
    let owned;
    let data = if sym.is_gs1() {
        // GS1 mode: rxing adds the FNC1 in first position (DataMatrix codeword 232, the QR
        // FNC1 mode indicator) and turns each GS into a separator.
        hints.Gs1Format = Some(true);
        if sym == Symbology2d::Gs1DataMatrix {
            // GS1 needs the compact encoder; square like the plain DataMatrix.
            hints.DataMatrixCompact = Some(true);
            hints.DataMatrixShape = Some(rxing::datamatrix::encoder::SymbolShapeHint::FORCE_SQUARE);
        }
        owned = gs1::element_string(data, gs1::GS).map_err(|p| p.message)?;
        owned.as_str()
    } else {
        data
    };
    if matches!(sym, Symbology2d::Qr | Symbology2d::Gs1Qr) {
        let level = match ecc {
            EccLevel::L => "L",
            EccLevel::M => "M",
            EccLevel::Q => "Q",
            EccLevel::H => "H",
        };
        hints.ErrorCorrection = Some(level.to_owned());
    }
    let m = encode(data, &format_2d(sym), &hints)?;
    let (w, h) = (m.width(), m.height());
    if w == 0 || h == 0 {
        return Err("encoder produced an empty symbol".to_owned());
    }
    let mut dark = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            dark.push(m.get(x, y));
        }
    }
    Ok(Modules {
        width: w,
        height: h,
        dark,
    })
}

/// Decode every code in `bitmap` after adding a white quiet zone.
pub(crate) fn decode(bitmap: &Bitmap1) -> Vec<DecodedCode> {
    let (bw, bh) = (bitmap.width(), bitmap.height());
    let (w, h) = (bw + 2 * QUIET_ZONE, bh + 2 * QUIET_ZONE);
    let (stride, margin) = (w as usize, QUIET_ZONE as usize);
    let mut luma = vec![255u8; stride * h as usize];
    for y in 0..bh {
        for x in 0..bw {
            if bitmap.get(x, y) {
                luma[(y as usize + margin) * stride + x as usize + margin] = 0;
            }
        }
    }
    decode_luma(luma, w, h)
}

/// Decode an image file (PNG, JPEG, BMP, WebP); a white margin is added around it.
pub(crate) fn decode_image(bytes: &[u8]) -> Result<Vec<DecodedCode>, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let img = if img.width().max(img.height()) > 2400 {
        img.resize(2400, 2400, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let g = img.to_luma8();
    let m = 16;
    let (w, h) = (g.width() + 2 * m, g.height() + 2 * m);
    let mut luma = vec![255u8; (w * h) as usize];
    for (x, y, p) in g.enumerate_pixels() {
        luma[((y + m) * w + x + m) as usize] = p.0[0];
    }
    Ok(decode_luma(luma, w, h))
}

fn decode_luma(luma: Vec<u8>, w: u32, h: u32) -> Vec<DecodedCode> {
    let Ok(source) = Luma8LuminanceSource::new(luma, w, h) else {
        return Vec::new();
    };
    let mut image = BinaryBitmap::new(HybridBinarizer::new(source));
    let hints = DecodeHints {
        TryHarder: Some(true),
        ..Default::default()
    };
    let mut reader = GenericMultipleBarcodeReader::new(MultiUseMultiFormatReader::default());
    let results = reader
        .decode_multiple_with_hints(&mut image, &hints)
        .unwrap_or_default();
    let set: BTreeSet<(String, String)> = results
        .iter()
        .map(|r| (format_name(r.getBarcodeFormat()), r.getText().to_owned()))
        .collect();
    set.into_iter()
        .map(|(format, text)| DecodedCode { format, text })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code128_has_no_quiet_zone() {
        let m = encode_1d("ABC", Symbology1d::Code128).unwrap();
        assert!(m[0] && m[m.len() - 1]);
        // start(11) + 3 data(33) + check(11) + stop(13)
        assert_eq!(m.len(), 68);
    }

    #[test]
    fn code128_forced_sets() {
        // Set C packs two digits per symbol: start + 3 + check + stop.
        assert_eq!(
            encode_1d("123456", Symbology1d::Code128C).unwrap().len(),
            68
        );
        // Set B spends one symbol per digit.
        assert_eq!(
            encode_1d("123456", Symbology1d::Code128B).unwrap().len(),
            101
        );
        assert!(encode_1d("12345", Symbology1d::Code128C).is_err());
        assert!(encode_1d("abc", Symbology1d::Code128A).is_err());
    }

    #[test]
    fn gs1_element_strings() {
        let f = FNC1;
        assert_eq!(
            gs1_element_string("(01)09501101530003(17)250101").unwrap(),
            format!("{f}010950110153000317250101")
        );
        assert_eq!(
            gs1_element_string("(10)ABC(21)XYZ").unwrap(),
            format!("{f}10ABC{f}21XYZ")
        );
        assert_eq!(
            gs1_element_string("(01)09501101530003(10)LOT7").unwrap(),
            format!("{f}010950110153000310LOT7")
        );
        assert_eq!(
            gs1_element_string("10ABC\u{1d}21X").unwrap(),
            format!("{f}10ABC{f}21X")
        );
        assert!(gs1_element_string("(01)123").is_err());
        assert!(gs1_element_string("(1A)x").is_err());
        assert!(gs1_element_string("(10").is_err());
        assert!(gs1_element_string("(10)").is_err());
        assert!(gs1_element_string("").is_err());
    }

    #[test]
    fn encoded_text_is_what_a_scanner_reads() {
        for (sym, data, want) in [
            (Symbology1d::Ean13, "590123412345", "5901234123457"),
            (Symbology1d::Ean13, "5901234123457", "5901234123457"),
            (Symbology1d::Ean8, "9638507", "96385074"),
            (Symbology1d::UpcA, "03600029145", "036000291452"),
            (Symbology1d::UpcE, "0123456", "01234565"),
            (Symbology1d::UpcE, "0425261", "04252614"),
            (Symbology1d::UpcE, "0123453", "01234531"),
            (Symbology1d::UpcE, "0123454", "01234543"),
            (Symbology1d::UpcE, "01234565", "01234565"),
            (
                Symbology1d::Gs1128,
                "(01)09501101530003(17)250101",
                "010950110153000317250101",
            ),
            (Symbology1d::Gs1128, "(10)ABC(21)XYZ", "10ABC21XYZ"),
            (Symbology1d::Gs1128, "10ABC\u{1d}21X", "10ABC21X"),
            (Symbology1d::Code128, "Labely-1", "Labely-1"),
            // Data the encoder rejects comes back unchanged.
            (Symbology1d::Ean13, "12AB", "12AB"),
            (Symbology1d::UpcE, "9123456", "9123456"),
        ] {
            assert_eq!(encoded_text(data, sym), want, "{sym:?} {data}");
        }
    }

    /// Decode a module grid drawn 4 dots per module and return (text, symbology identifier).
    fn read_2d(m: &Modules) -> Option<(String, String)> {
        use rxing::{RXingResultMetadataType, RXingResultMetadataValue, Reader};
        let (s, q) = (4, 8);
        let (w, h) = ((m.width + 2 * q) * s, (m.height + 2 * q) * s);
        let mut luma = vec![255u8; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let (mx, my) = ((x / s).checked_sub(q), (y / s).checked_sub(q));
                if let (Some(mx), Some(my)) = (mx, my)
                    && mx < m.width
                    && my < m.height
                    && m.get(mx, my)
                {
                    luma[(y * w + x) as usize] = 0;
                }
            }
        }
        let source = Luma8LuminanceSource::new(luma, w, h).ok()?;
        let mut image = BinaryBitmap::new(HybridBinarizer::new(source));
        let r = MultiUseMultiFormatReader::default()
            .decode(&mut image)
            .ok()?;
        let id = match r
            .getRXingResultMetadata()
            .get(&RXingResultMetadataType::SYMBOLOGY_IDENTIFIER)
        {
            Some(RXingResultMetadataValue::SymbologyIdentifier(id)) => id.clone(),
            _ => String::new(),
        };
        Some((r.getText().to_owned(), id))
    }

    #[test]
    fn gs1_2d_codes_mark_fnc1_in_first_position() {
        let data = "(01)09501101530003(10)LOT7(17)250101";
        let text = "010950110153000310LOT7\u{1d}17250101".to_owned();
        // ISO/IEC 15424 symbology identifiers: ]d2 is GS1 DataMatrix, ]Q3 is GS1 QR.
        for (sym, id) in [
            (Symbology2d::Gs1DataMatrix, "]d2"),
            (Symbology2d::Gs1Qr, "]Q3"),
        ] {
            let m = encode_2d(data, sym, EccLevel::M).unwrap();
            assert_eq!(read_2d(&m), Some((text.clone(), id.to_owned())), "{sym:?}");
        }
        // The plain symbologies carry no GS1 marker.
        let m = encode_2d(
            "010950110153000310LOT7",
            Symbology2d::DataMatrix,
            EccLevel::M,
        )
        .unwrap();
        assert_eq!(read_2d(&m).map(|r| r.1), Some("]d1".to_owned()));
        // Invalid GS1 data is refused with the AI and the rule.
        assert_eq!(
            encode_2d("(01)09501101530004", Symbology2d::Gs1Qr, EccLevel::M),
            Err("AI (01) check digit should be 3, not 4".to_owned())
        );
    }

    #[test]
    fn itf14_completes_and_checks_the_check_digit() {
        assert_eq!(
            itf14_digits("1234567890123"),
            Ok("12345678901231".to_owned())
        );
        assert_eq!(
            itf14_digits("09501101530003"),
            Ok("09501101530003".to_owned())
        );
        assert!(itf14_digits("09501101530004").is_err());
        assert!(itf14_digits("123").is_err());
        assert!(itf14_digits("123456789012A").is_err());
        let m = encode_1d("1234567890123", Symbology1d::Itf14).unwrap();
        assert_eq!(m, encode_1d("12345678901231", Symbology1d::Itf).unwrap());
        assert_eq!(
            encoded_text("1234567890123", Symbology1d::Itf14),
            "12345678901231"
        );
    }

    /// MSI has no decoder in rxing, so its encoder is checked against the specification:
    /// the check digits and the bar pattern of every digit.
    #[test]
    fn msi_structure_and_check_digits() {
        // Worked example: 1234567 has the mod-10 check digit 4.
        assert_eq!(msi_check_digit("1234567"), 4);
        assert_eq!(msi_check_digit("80523"), 4);
        assert_eq!(msi_check_digit("0"), 0);
        assert_eq!(
            msi_digits("1234567", Symbology1d::Msi),
            Ok("12345674".to_owned())
        );
        assert_eq!(
            msi_digits("1234567", Symbology1d::Msi1010),
            Ok("123456741".to_owned())
        );
        assert_eq!(
            msi_digits("1234567", Symbology1d::MsiPlain),
            Ok("1234567".to_owned())
        );
        assert!(msi_digits("12A", Symbology1d::Msi).is_err());
        assert!(msi_digits("", Symbology1d::Msi).is_err());
        let bits = |s: &str| s.chars().map(|c| c == '1').collect::<Vec<bool>>();
        // Start 110, digit 0 = 100 100 100 100, digit 9 (1001) = 110 100 100 110, stop 1001.
        let m = encode_1d("09", Symbology1d::MsiPlain).unwrap();
        assert_eq!(
            m,
            bits(concat!("110", "100100100100", "110100100110", "1001"))
        );
        // Every digit is 12 modules: start 3 + 12 per digit + stop 4.
        let m = encode_1d("1234567", Symbology1d::Msi).unwrap();
        assert_eq!(m.len(), 3 + 12 * 8 + 4);
        assert!(m[0] && *m.last().unwrap());
        assert_eq!(encoded_text("1234567", Symbology1d::Msi), "12345674");
    }

    #[test]
    fn ean13_is_95_modules() {
        assert_eq!(
            encode_1d("590123412345", Symbology1d::Ean13).unwrap().len(),
            95
        );
        assert!(encode_1d("12AB", Symbology1d::Ean13).is_err());
    }

    #[test]
    fn qr_is_square_without_margin() {
        let m = encode_2d("hello", Symbology2d::Qr, EccLevel::M).unwrap();
        assert_eq!((m.width, m.height), (21, 21));
        assert!(m.get(0, 0) && m.get(20, 0) && m.get(0, 20));
    }

    /// The share-link QR limit (ADR-0057) is the byte-mode capacity of version 30 at M:
    /// a link of `MAX_QR_BYTES` is at most 137 modules wide, one byte more is not.
    #[test]
    fn share_link_qr_limit_is_version_30_at_m() {
        use labely_core::share::{LINK_PREFIX, MAX_QR_BYTES};
        let fill = |n: usize| {
            let body: String = "aZ0-_"
                .chars()
                .cycle()
                .take(n - LINK_PREFIX.len())
                .collect();
            format!("{LINK_PREFIX}v1.{body}")[..n].to_owned()
        };
        let m = encode_2d(&fill(MAX_QR_BYTES), Symbology2d::Qr, EccLevel::M).unwrap();
        assert_eq!(m.width, 17 + 4 * 30, "version 30");
        let m = encode_2d(&fill(MAX_QR_BYTES + 1), Symbology2d::Qr, EccLevel::M).unwrap();
        assert!(m.width > 17 + 4 * 30, "version 31 or more");
    }

    #[test]
    fn all_symbologies_encode() {
        let cases: &[(Symbology1d, &str)] = &[
            (Symbology1d::Code128, "Labely-1"),
            (Symbology1d::Code39, "LABELY"),
            (Symbology1d::Code93, "LABELY"),
            (Symbology1d::Ean13, "590123412345"),
            (Symbology1d::Ean8, "9638507"),
            (Symbology1d::UpcA, "03600029145"),
            (Symbology1d::UpcE, "0123456"),
            (Symbology1d::Itf, "123456"),
            (Symbology1d::Codabar, "A123456A"),
            (Symbology1d::Code128A, "LABELY-1"),
            (Symbology1d::Code128B, "Labely-1"),
            (Symbology1d::Code128C, "123456"),
            (Symbology1d::Gs1128, "(01)09501101530003(17)250101"),
            (Symbology1d::Itf14, "1234567890123"),
            (Symbology1d::Msi, "1234567"),
            (Symbology1d::Msi1010, "1234567"),
            (Symbology1d::MsiPlain, "1234567"),
        ];
        for (s, d) in cases {
            assert!(encode_1d(d, *s).is_ok(), "{s:?}");
        }
        for s in [
            Symbology2d::Qr,
            Symbology2d::DataMatrix,
            Symbology2d::Pdf417,
            Symbology2d::Aztec,
        ] {
            assert!(encode_2d("Labely 123", s, EccLevel::M).is_ok(), "{s:?}");
        }
        for s in [Symbology2d::Gs1DataMatrix, Symbology2d::Gs1Qr] {
            assert!(
                encode_2d("(01)09501101530003", s, EccLevel::M).is_ok(),
                "{s:?}"
            );
        }
    }
}
