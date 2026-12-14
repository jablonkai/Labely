//! PDF rasterising (ADR-0053). The PDFs are built here; nothing is compared pixel by pixel,
//! so the tests hold on every platform: they look at sizes, ink in known places and the
//! codes that decode.

use labely_core::document::{Crop, Symbology1d};
use labely_core::services::{
    MAX_PDF_BYTES, MAX_PDF_SIDE_PX, PdfError, PdfRaster, PdfRequest, Renderer,
};
use labely_render::LabelRenderer;
use labely_render::pdf::limits::{MAX_IMAGE_PIXELS, MAX_STREAM_DECODED};

use super::*;

/// A PDF file of the numbered objects `1..`, with a correct cross-reference table. Object 1
/// is the catalog.
fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut o = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    o.extend(data);
    o.extend(b"\nendstream");
    o
}

fn obj(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

/// One page per `(page dict entries, content)`, with Helvetica (not embedded) as `/F1`.
fn pages(specs: &[(&str, &str)]) -> Vec<u8> {
    let n = specs.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let mut objects = vec![
        obj("<< /Type /Catalog /Pages 2 0 R >>"),
        obj(&format!(
            "<< /Type /Pages /Kids [{}] /Count {n} >>",
            kids.join(" ")
        )),
        obj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"),
    ];
    for (i, (entries, content)) in specs.iter().enumerate() {
        objects.push(obj(&format!(
            "<< /Type /Page /Parent 2 0 R {entries} /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> >> >>",
            5 + 2 * i
        )));
        objects.push(stream("", content.as_bytes()));
    }
    pdf(&objects)
}

/// 200×144 pt: "Labely" in Helvetica near the top and a black 60×40 pt box whose top-left
/// corner is 20 pt from the left and 84 pt from the top.
const PLAIN: (&str, &str) = (
    "/MediaBox [0 0 200 144]",
    "BT /F1 18 Tf 20 100 Td (Labely) Tj ET 20 20 60 40 re f",
);

fn raster(
    bytes: &[u8],
    page: usize,
    crop: Option<Crop>,
    pixels: Option<(u32, u32)>,
) -> Result<PdfRaster, PdfError> {
    LabelRenderer::new().rasterise_pdf(bytes, &PdfRequest { page, crop, pixels })
}

fn gray(r: &PdfRaster) -> image::GrayImage {
    image::load_from_memory(r.png.as_deref().expect("a png"))
        .expect("decodes")
        .to_luma8()
}

/// Share of dark pixels in a box given in fractions of the image.
fn ink(img: &image::GrayImage, left: f64, top: f64, right: f64, bottom: f64) -> f64 {
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let (x0, x1) = ((left * w) as u32, (right * w) as u32);
    let (y0, y1) = ((top * h) as u32, (bottom * h) as u32);
    let mut dark = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            dark += u32::from(img.get_pixel(x, y).0[0] < 128);
        }
    }
    f64::from(dark) / f64::from(((x1 - x0) * (y1 - y0)).max(1))
}

fn assert_mm(got: f64, want: f64) {
    assert!((got - want).abs() < 0.01, "{got} mm, expected {want}");
}

#[test]
fn page_count_and_size_without_a_raster() {
    let bytes = pages(&[PLAIN, ("/MediaBox [0 0 595.276 841.89]", "")]);
    let first = raster(&bytes, 0, None, None).unwrap();
    assert_eq!(first.pages, 2);
    assert_mm(first.page_width_mm, 200.0 * 25.4 / 72.0);
    assert_mm(first.page_height_mm, 144.0 * 25.4 / 72.0);
    assert!(first.png.is_none());
    let second = raster(&bytes, 1, None, None).unwrap();
    assert_mm(second.page_width_mm, 210.0);
    assert_mm(second.page_height_mm, 297.0);
}

#[test]
fn vector_shapes_and_a_standard_font_are_drawn() {
    let bytes = pages(&[PLAIN]);
    let img = gray(&raster(&bytes, 0, None, Some((400, 288))).unwrap());
    assert_eq!((img.width(), img.height()), (400, 288));
    // The box: 20–80 pt from the left, 84–124 pt from the top.
    assert!(ink(&img, 0.11, 0.60, 0.39, 0.85) > 0.99);
    // Helvetica is not in the file: the built-in substitute draws the word.
    let text = ink(&img, 0.08, 0.15, 0.45, 0.35);
    assert!((0.05..0.6).contains(&text), "text ink {text}");
    // Nothing on the right half.
    assert!(ink(&img, 0.5, 0.0, 1.0, 1.0) < 0.001);
}

#[test]
fn crop_draws_only_that_part_at_the_asked_size() {
    let bytes = pages(&[PLAIN]);
    // Exactly the black box.
    let crop = Crop {
        left: 20.0 / 200.0,
        top: 84.0 / 144.0,
        right: 80.0 / 200.0,
        bottom: 124.0 / 144.0,
    };
    let img = gray(&raster(&bytes, 0, Some(crop), Some((120, 80))).unwrap());
    assert_eq!((img.width(), img.height()), (120, 80));
    assert!(ink(&img, 0.02, 0.02, 0.98, 0.98) > 0.99);
    // A crop that starts in the middle of the box: black on the left, white on the right.
    let crop = Crop {
        left: 50.0 / 200.0,
        top: 84.0 / 144.0,
        right: 110.0 / 200.0,
        bottom: 124.0 / 144.0,
    };
    let img = gray(&raster(&bytes, 0, Some(crop), Some((120, 80))).unwrap());
    assert!(ink(&img, 0.0, 0.0, 0.48, 1.0) > 0.99);
    assert!(ink(&img, 0.52, 0.0, 1.0, 1.0) < 0.01);
}

#[test]
fn page_rotation_and_crop_box_give_the_displayed_page() {
    let rotated = ("/MediaBox [0 0 200 144] /Rotate 90", PLAIN.1);
    let bytes = pages(&[rotated]);
    let info = raster(&bytes, 0, None, None).unwrap();
    assert_mm(info.page_width_mm, 144.0 * 25.4 / 72.0);
    assert_mm(info.page_height_mm, 200.0 * 25.4 / 72.0);
    // Turned clockwise, the box is 20–60 pt from the left and 20–80 pt from the top.
    let img = gray(&raster(&bytes, 0, None, Some((288, 400))).unwrap());
    assert!(ink(&img, 0.16, 0.12, 0.40, 0.38) > 0.99);
    assert!(ink(&img, 0.5, 0.5, 1.0, 1.0) < 0.001);

    // A crop box is the page: here it is the black box alone.
    let boxed = ("/MediaBox [0 0 200 144] /CropBox [20 20 80 60]", PLAIN.1);
    let bytes = pages(&[boxed]);
    let info = raster(&bytes, 0, None, None).unwrap();
    assert_mm(info.page_width_mm, 60.0 * 25.4 / 72.0);
    assert_mm(info.page_height_mm, 40.0 * 25.4 / 72.0);
    let img = gray(&raster(&bytes, 0, None, Some((60, 40))).unwrap());
    assert!(ink(&img, 0.05, 0.05, 0.95, 0.95) > 0.99);
}

#[test]
fn an_embedded_truetype_font_is_drawn() {
    let font =
        std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fonts/NotoSans-Regular.ttf"))
            .unwrap();
    let widths = vec!["600"; 95].join(" ");
    let content = "BT /F1 24 Tf 10 60 Td (Labely 417) Tj ET";
    let bytes = pdf(&[
        obj("<< /Type /Catalog /Pages 2 0 R >>"),
        obj("<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        obj(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 144] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>",
        ),
        stream("", content.as_bytes()),
        obj(&format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /NotoSans-Regular /FirstChar 32 \
             /LastChar 126 /Widths [{widths}] /Encoding /WinAnsiEncoding \
             /FontDescriptor 6 0 R >>"
        )),
        obj(
            "<< /Type /FontDescriptor /FontName /NotoSans-Regular /Flags 32 \
             /FontBBox [-600 -300 1500 1100] /ItalicAngle 0 /Ascent 1069 /Descent -293 \
             /CapHeight 714 /StemV 80 /FontFile2 7 0 R >>",
        ),
        stream(&format!("/Length1 {}", font.len()), &font),
    ]);
    let img = gray(&raster(&bytes, 0, None, Some((400, 288))).unwrap());
    // The baseline is 84 pt from the top; the glyphs sit above it.
    let text = ink(&img, 0.04, 0.42, 0.9, 0.60);
    assert!((0.05..0.6).contains(&text), "text ink {text}");
    assert!(ink(&img, 0.0, 0.7, 1.0, 1.0) < 0.001);
}

/// A Code 128 label rendered by the label renderer, for the two barcode round trips.
fn barcode_label() -> Bitmap1 {
    let mut d = Doc::new(60.0, 25.0);
    d.add(
        5.0,
        3.0,
        50.0,
        19.0,
        0.0,
        ElementKind::Barcode(BarcodeProps {
            data: "LBY-000417".into(),
            symbology: Symbology1d::Code128,
            human_readable: HumanReadable::None,
            text_size_pt: 8.0,
        }),
    );
    LabelRenderer::new()
        .render(&d.doc, &RenderOptions::at_dpi(203))
        .unwrap()
        .bitmap
}

fn decoded(r: &PdfRaster) -> Vec<String> {
    LabelRenderer::new()
        .decode_image(r.png.as_deref().unwrap())
        .unwrap()
        .into_iter()
        .map(|c| c.text)
        .collect()
}

#[test]
fn a_barcode_in_an_embedded_image_still_decodes() {
    // Labely's own PDF export: one 1-bit image per page.
    let label = barcode_label();
    let bytes = labely_core::pdf::write_pdf(std::slice::from_ref(&label), 60.0, 25.0, "t");
    let info = raster(&bytes, 0, None, None).unwrap();
    assert_mm(info.page_width_mm, 60.0);
    assert_mm(info.page_height_mm, 25.0);
    let out = raster(&bytes, 0, None, Some((label.width(), label.height()))).unwrap();
    assert_eq!(decoded(&out), ["LBY-000417"]);
}

#[test]
fn a_vector_barcode_decodes_also_cropped_out_of_an_a4_page() {
    // The bars of the label's middle row as filled rectangles, 0.125 mm a dot, placed
    // 30 mm from the left and 40 mm from the top of an A4 page.
    let label = barcode_label();
    let mm = 72.0 / 25.4;
    let dot = 0.125 * mm;
    let y = label.height() / 2;
    let mut content = String::new();
    for x in (0..label.width()).filter(|&x| label.get(x, y)) {
        content.push_str(&format!(
            "{:.3} {:.3} {:.3} {:.3} re\n",
            30.0 * mm + f64::from(x) * dot,
            841.89 - 60.0 * mm,
            dot,
            20.0 * mm
        ));
    }
    content.push_str("f\nBT /F1 10 Tf 60 700 Td (not on the label) Tj ET");
    let bytes = pages(&[("/MediaBox [0 0 595.276 841.89]", &content)]);
    // The bars span 30–90 mm × 40–60 mm; crop with a quiet zone around them.
    let crop = Crop {
        left: 25.0 / 210.0,
        top: 35.0 / 297.0,
        right: 95.0 / 210.0,
        bottom: 65.0 / 297.0,
    };
    // 70 × 30 mm at 203 dpi.
    let out = raster(&bytes, 0, Some(crop), Some((559, 240))).unwrap();
    assert_eq!(decoded(&out), ["LBY-000417"]);
    let img = gray(&out);
    let bars = ink(&img, 0.1, 0.2, 0.9, 0.8);
    assert!((0.2..0.8).contains(&bars), "bar ink {bars}");
}

#[test]
fn password_protected_files_are_refused_and_owner_only_ones_open() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let locked = std::fs::read(dir.join("password.pdf")).unwrap();
    assert_eq!(raster(&locked, 0, None, None), Err(PdfError::Encrypted));
    // Encrypted with an empty user password, as many generators do to restrict editing.
    let open = std::fs::read(dir.join("owner-password-only.pdf")).unwrap();
    let img = gray(&raster(&open, 0, None, Some((400, 288))).unwrap());
    assert!(ink(&img, 0.11, 0.60, 0.39, 0.85) > 0.99);
}

#[test]
fn broken_files_give_errors() {
    let invalid = |r: Result<PdfRaster, PdfError>| matches!(r, Err(PdfError::Invalid(_)));
    assert!(invalid(raster(b"", 0, None, None)));
    assert!(invalid(raster(
        b"\x89PNG\r\n\x1a\n not a pdf",
        0,
        None,
        None
    )));
    assert!(invalid(raster(b"%PDF-1.7\n", 0, None, None)));
    assert!(invalid(raster(
        b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog /Pages 9 0 R >>\nendobj\n\xff\xfe garbage",
        0,
        None,
        Some((10, 10))
    )));
    // No pages.
    let empty = pdf(&[
        obj("<< /Type /Catalog /Pages 2 0 R >>"),
        obj("<< /Type /Pages /Kids [] /Count 0 >>"),
    ]);
    assert!(invalid(raster(&empty, 0, None, None)));
    // A page tree that points at itself.
    let looped = pdf(&[
        obj("<< /Type /Catalog /Pages 2 0 R >>"),
        obj("<< /Type /Pages /Kids [2 0 R 2 0 R] /Count 2 >>"),
    ]);
    assert!(raster(&looped, 0, None, Some((10, 10))).is_err());
}

#[test]
fn truncated_and_corrupted_files_never_panic() {
    let good = pages(&[PLAIN, PLAIN]);
    // Cut anywhere: the rasteriser may rebuild what is left or refuse, but it answers.
    for cut in (0..good.len()).step_by(7) {
        let _ = raster(&good[..cut], 0, None, Some((50, 36)));
    }
    // Flip one byte at a time through the file.
    for at in (9..good.len()).step_by(5) {
        let mut bad = good.clone();
        bad[at] ^= 0x5a;
        let _ = raster(&bad, 1, None, Some((50, 36)));
    }
    // A content stream of unbalanced and unknown operators, and a self-referencing form.
    let nasty = pdf(&[
        obj("<< /Type /Catalog /Pages 2 0 R >>"),
        obj("<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        obj(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R \
             /Resources << /XObject << /X 5 0 R >> >> >>",
        ),
        stream(
            "",
            b"Q Q Q q q q /X Do 1e99 0 0 1e99 0 0 cm 0 0 1e30 1e30 re f BT ET ET zz",
        ),
        stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] \
             /Resources << /XObject << /X 5 0 R >> >>",
            b"/X Do /X Do",
        ),
    ]);
    assert!(raster(&nasty, 0, None, Some((50, 50))).is_ok());
}

#[test]
fn limits_on_pages_pixels_and_bytes() {
    let bytes = pages(&[PLAIN]);
    assert_eq!(
        raster(&bytes, 1, None, None),
        Err(PdfError::NoSuchPage { page: 2, pages: 1 })
    );
    let too_large = |r: Result<PdfRaster, PdfError>| matches!(r, Err(PdfError::TooLarge(_)));
    assert!(too_large(raster(
        &bytes,
        0,
        None,
        Some((MAX_PDF_SIDE_PX + 1, 10))
    )));
    assert!(too_large(raster(&bytes, 0, None, Some((8000, 8000)))));
    assert!(too_large(raster(&bytes, 0, None, Some((0, 10)))));
    // A page far beyond the 200 inch limit of the format.
    let huge = pages(&[(
        "/MediaBox [0 0 2000000 2000000]",
        "0 0 2000000 2000000 re f",
    )]);
    assert!(too_large(raster(&huge, 0, None, None)));
    assert!(too_large(raster(&huge, 0, None, Some((100, 100)))));
    // An inverted crop.
    let crop = Crop {
        left: 0.6,
        top: 0.0,
        right: 0.4,
        bottom: 1.0,
    };
    assert!(matches!(
        raster(&bytes, 0, Some(crop), Some((10, 10))),
        Err(PdfError::Invalid(_))
    ));
    let mut big = b"%PDF-1.4\n".to_vec();
    big.resize(MAX_PDF_BYTES + 1, b' ');
    assert!(too_large(raster(&big, 0, None, None)));
}

/// One page that draws image `/I`, plus the objects after it (the image is object 5).
fn with_image(image: Vec<u8>, more: &[Vec<u8>]) -> Vec<u8> {
    let mut objects = vec![
        obj("<< /Type /Catalog /Pages 2 0 R >>"),
        obj("<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
        obj(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R \
             /Resources << /XObject << /I 5 0 R >> >> >>",
        ),
        stream("", b"100 0 0 100 0 0 cm /I Do"),
        image,
    ];
    objects.extend_from_slice(more);
    pdf(&objects)
}

fn too_large(r: Result<PdfRaster, PdfError>) -> bool {
    matches!(r, Err(PdfError::TooLarge(_)))
}

#[test]
fn streams_that_decode_to_too_much_are_refused_before_drawing() {
    // A content stream of spaces that inflates 1000-fold, just over the per-stream limit.
    let spaces = vec![b' '; (MAX_STREAM_DECODED + 1024) as usize];
    let bomb = miniz_oxide::deflate::compress_to_vec_zlib(&spaces, 6);
    drop(spaces);
    assert!(bomb.len() < 1024 * 1024, "{} bytes", bomb.len());
    let content = |filter: &str, data: &[u8]| {
        pdf(&[
            obj("<< /Type /Catalog /Pages 2 0 R >>"),
            obj("<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
            obj("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>"),
            stream(filter, data),
            obj("/FlateDecode"),
        ])
    };
    let flate = content("/Filter /FlateDecode", &bomb);
    assert!(too_large(raster(&flate, 0, None, None)));
    assert!(too_large(raster(&flate, 0, None, Some((10, 10)))));
    // The same wrapped in hex, and with its filter given by reference (the object pass).
    let hex: String = bomb.iter().map(|b| format!("{b:02x}")).collect();
    let wrapped = content("/Filter [/AHx /Fl]", hex.as_bytes());
    assert!(too_large(raster(&wrapped, 0, None, None)));
    let by_ref = content("/Filter [5 0 R]", &bomb);
    assert!(too_large(raster(&by_ref, 0, None, None)));
    // Run-length: 128 bytes from every 2.
    let runs: Vec<u8> = [129u8, b' ']
        .repeat((MAX_STREAM_DECODED / 128 + 8) as usize)
        .into_iter()
        .chain([128])
        .collect();
    let rle = content("/Filter /RunLengthDecode", &runs);
    assert!(too_large(raster(&rle, 0, None, None)));
    // Below the limit the same kind of stream draws.
    let small = miniz_oxide::deflate::compress_to_vec_zlib(&[b' '; 1 << 20], 6);
    assert!(
        raster(
            &content("/Filter /FlateDecode", &small),
            0,
            None,
            Some((10, 10))
        )
        .is_ok()
    );
}

#[test]
fn images_that_declare_too_many_pixels_are_refused() {
    let side = (MAX_IMAGE_PIXELS as f64).sqrt() as u64 + 1;
    let huge = stream(
        &format!(
            "/Type /XObject /Subtype /Image /Width {side} /Height {side} /BitsPerComponent 8 \
             /ColorSpace /DeviceGray /Filter /DCTDecode"
        ),
        b"\xff\xd8 not much of a JPEG",
    );
    assert!(too_large(raster(&with_image(huge, &[]), 0, None, None)));
    // A small image draws: a 2 × 2 checker scaled over the page.
    let checker = stream(
        "/Type /XObject /Subtype /Image /Width 2 /Height 2 /BitsPerComponent 8 \
         /ColorSpace /DeviceGray",
        &[0, 255, 255, 0],
    );
    let img = gray(&raster(&with_image(checker, &[]), 0, None, Some((100, 100))).unwrap());
    assert!(ink(&img, 0.05, 0.05, 0.45, 0.45) > 0.99);
    assert!(ink(&img, 0.55, 0.05, 0.95, 0.45) < 0.01);
}
