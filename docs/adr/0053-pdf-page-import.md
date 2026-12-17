# ADR-0053: PDF page import with a crop

- Status: proposed
- Date: 2026-12-14

## Context
A PDF could not be imported (issue #217). The common case is a shipping label that arrives as
an A4 PDF and has to be cut out and printed on a thermal roll. DYMO Connect, NiimBlue and the
NIIMBOT app do it. ADR-0018 left it out because no small, permissive, pure-Rust PDF rasteriser
fitted. This ADR updates that point of ADR-0018.

The ecosystem on 2026-12-14, checked on crates.io and in the crate sources:

| Crate | Licence | Verdict |
|---|---|---|
| `hayro` 0.10.0 (2026-12-07, monthly releases) | Apache-2.0 OR MIT | Pure Rust, MSRV 1.92 (the toolchain is 1.100.0). Taken. |
| `mupdf` 0.8.0 | AGPL-3.0 | Out (ADR-0002). |
| `pdfium-render` 0.9.7 | MIT OR Apache-2.0 | Binds the native Pdfium library: a binary of several MB per target to ship and load, and no pure-Rust build. Rejected. |
| `pdf-render` 2.0.2 | Apache-2.0 OR MIT | A young stack of the same kind (5.9 k downloads). Not evaluated further. |

Rejected: the platform renderers (PDFKit on macOS and iOS, `PdfRenderer` on Android) handing a
bitmap to `element.add_image`. The CLI, MCP and the studio on Linux and Windows would have no
PDF import, the phone shells would call platform code instead of one command (ADR-0042), and
the same file would look different on each platform.

Facts about `hayro`, measured in this repo:
- **Licences.** Its tree is 80 crates, 15 of them new in `Cargo.lock`; none has a build script
  or C code. All licences are in `deny.toml`. It embeds the 14 standard fonts as the Foxit
  fonts of Pdfium (BSD-3-Clause), the CMaps and a CC0 ICC profile. `cargo deny check` passes.
- **Quality.** A two-page A4 test PDF written with CoreGraphics (embedded Noto Sans and
  Helvetica subsets with Hungarian accents, a vector Code 128, a QR code as an image, a gray
  gradient image) looks the same as poppler's `pdftoppm` at 203 dpi, both codes decode with
  rxing, and a 799 × 1199 px crop takes 8 ms.
- **Size.** This is the cost:

  | Artefact | Before | After | Growth |
  |---|---|---|---|
  | `labely` CLI, `release` | 29 738 448 | 36 356 240 | +6.62 MB |
  | `labely` CLI, `dist` profile (what ships) | 30 043 264 | 36 691 472 | +6.65 MB |
  | the same, stripped | 23 888 088 | 29 092 776 | +5.20 MB |
  | Android arm64 `liblabely_ffi.so`, stripped as in the APK | 15 301 192 | 20 794 984 | +5.49 MB |
  | the same, gzip -9 (download per ABI) | 6 314 394 | 8 733 417 | +2.42 MB |

  Without the embedded fonts and CMaps it is 0.73 MB less, and a PDF that uses Helvetica
  without embedding it has no text. JPEG 2000, JBIG2, ICC and brotli are not optional in hayro.
- **Targets.** Built: macOS arm64 (`release`, `dist`), Android arm64-v8a, armeabi-v7a and
  x86_64 (cargo-ndk), iOS and the iOS simulator (`cargo xtask xcframework`). *Not built
  locally:* Linux and Windows; CI is their first build.

## Decision
- **In the engine.** `labely-render` rasterises with hayro (`crates/render/src/pdf.rs`) behind
  the service method `Renderer::rasterise_pdf` (`crates/core/src/services.rs`), and two
  commands in `crates/core/src/commands/pdf.rs` use it. Every frontend gets the feature from
  the registry.
- **`pdf.page`** (query): `path` or `data_base64`, `page` (1-based, default 1), `crop`,
  `max_px` (default 1024, at most 2048, 0 for none) → `pages`, `page`, `page_width_mm`,
  `page_height_mm`, `width_mm`, `height_mm`, `png_base64` (8-bit gray), `width_px`,
  `height_px`. It is what a page picker and a crop view need.
- **`element.add_pdf_page`** (edit, one undo step): the same source, `page` and `crop`, an
  optional frame, `dpi`, and the image options of `element.add_image`. It embeds a PNG asset
  and adds an ordinary image element, so printing, dithering and the document format are
  untouched.
  - *Why new commands:* `doc.open` makes a document, and a PDF page is a picture on a label
    (`doc.open` on a `.pdf` now hints at the command). `element.add_image` stores the file it
    is given; a PDF would need a page, a crop and a renderer there, and its `crop` property
    means something else (a part of the stored image, applied at every render).
  - *Crop:* the existing `Crop` type: `left`, `top`, `right`, `bottom` as fractions 0–1 of the
    page as displayed (after `/Rotate` and the crop box), origin at the top left. The crop is
    applied when rasterising: only that part is drawn and stored.
  - *Frame:* without `width_mm` and `height_mm` the part is placed at its true size, shrunk to
    fit the label, and centred; with one of them the other follows the aspect ratio.
  - *Resolution:* the part is rasterised for the frame at `dpi` (default: the label's printer
    model, else 203), so a pixel is a printer dot and vector text and bars stay sharp.
  - *Dither:* `threshold` by default, not the `floyd_steinberg` of photos.
- **Untrusted input.** A PDF comes from somebody else. The bounds: 32 MiB per file, pages up
  to 5080 mm a side (the format's own limit), rasters up to 8192 px a side and 16 million px,
  previews up to 2048 px. A password-protected file is refused with its own message; one with
  an empty user password opens. hayro limits its own recursion (object nesting, nested forms
  and patterns, colour spaces, functions), but not what a stream decodes to: a 1 MB Flate
  stream of spaces took 1 GB of memory in it, so a 32 MiB file could ask for 32 GB.
  `crates/render/src/pdf/limits.rs` therefore measures every stream before hayro decodes it,
  with fixed buffers: Flate, LZW and run-length streams (also behind ASCIIHex and ASCII85)
  are decoded and only counted, at most 128 MiB a stream and 512 MiB a file, and an image
  may declare at most 50 million px (A4 at 600 dpi is 35 million). A scan of the raw bytes
  runs before hayro parses the file (it decodes cross-reference and object streams while
  loading); a pass over hayro's objects then sees encrypted streams and filters given by
  reference. The scan reads the dictionary before each `stream` with hayro's own parser, so
  escaped names, comments and strings mean the same to both. Where it cannot know the filters
  (a dictionary over 64 KiB, a reference) it tries Flate, LZW and run-length, also behind the
  text encodings, and keeps the largest result. Over a limit the file is refused as too large.
- **Panics.** The rasteriser runs inside `catch_unwind`, so a panic in it becomes
  `bad_params` (and the session's own guard would turn one into `internal`). No Cargo profile
  of the workspace sets `panic = "abort"` (`dev`, `release`, `dist`; cargo-ndk and
  `cargo xtask xcframework` build with `dev` or `release`), so this holds on the phones too.
  It does not cover a stack overflow or an abort. Time is not limited: a file can still make
  hayro compute for long within the bounds, and an object stream of an encrypted file, or a
  JPEG 2000 image that declares other dimensions in its codestream than in its dictionary,
  is decoded before or outside the checks.
- **A cargo feature.** hayro is the optional dependency of the `pdf` feature of
  `labely-render` (on by default). `labely-printers` forwards it, and `labely-studio`,
  `labely-cli` and `labely-ffi` have a `pdf` feature that is on by default. MCP is served by
  the CLI and the studio and has no feature of its own. Without it both commands answer
  `disabled` ("this renderer cannot read PDF files"). `cargo xtask ci` also runs clippy on
  `labely-render`, `labely-printers`, `labely-cli`, `labely-studio` and `labely-ffi` with
  `--no-default-features`, and the render and CLI tests of that state. It is the way out if 5 MB is too much for a phone:
  `cargo ndk … build -p labely-ffi --no-default-features`.
- **Frontends.**
  - *Studio:* Insert → PDF page…, and File → Open on a `.pdf` while a label is open
    (`crates/studio/src/pdf_import.rs`): the pages, a preview to drag the crop on, the four
    crop edges of the image inspector as numbers, Import.
  - *Android and iOS:* Insert → PDF page opens the system file picker, then a sheet with the
    page stepper, the preview to drag the crop on, and Import (`PdfSheet.kt`,
    `PdfSheet.swift`, `PdfImport.swift` in LabelyKit). Android sends the file as
    `data_base64`, like pictures; iOS copies it to `imports/` and passes the `path`, so the
    file is not held in memory three times (#262). `design/labely-mobile.figcraft` has no screen for it; the
    sheet reuses the existing sheet, stepper and button styles.
  - *CLI and MCP:* `labely run label.labely --cmd element.add_pdf_page --params
    '{"path":"parcel.pdf","crop":{…}}' --save`, or `command_run` over MCP.

## Consequences
- Two commands are added (`pdf.page`, `element.add_pdf_page`). `API_VERSION` stays 3, as no
  release is tagged yet; the schema hash is new.
- The binaries grow by the table above. The maintainer can revisit it with the feature.
- Tests build their PDFs in code and assert sizes, ink in known places and decoded barcodes,
  not pixels, so they do not depend on the platform. The two encrypted fixtures in
  `crates/render/tests/fixtures/` (1.3 KB each) were made with qpdf from such a file. The
  decode limits are tested with Flate, hex-wrapped, by-reference and run-length bombs built
  in the test, and an image that declares too many pixels.
- Not done: importing every page at once as records (`data.attach_images` takes pictures
  only), a password prompt, finding the label on the page automatically, and vector import.
  Android sends the whole file as base64 for every page it previews.
- Nothing ran on a phone, on Linux or on Windows.
