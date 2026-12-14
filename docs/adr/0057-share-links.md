# ADR-0057: Share a label as a link or QR code

- Status: proposed
- Date: 2026-12-14

## Context
A label could only be shared as a `.labely` file (issue #221). NiimBlue shares a label as a
URL, Brother's Design&Print 2 as a QR code, and the NIIMBOT app through its cloud. Labely is
offline and has no accounts, so the label itself has to travel in the link. No compact
serialisation existed, and no frontend registered a URL scheme. The repo documents no web
domain the project owns (the homepage is a GitHub repository).

## Decision
- **Link form.** `labely://open#v1.<payload>`. A custom scheme, as https app links (Android App
  Links, iOS Universal Links) need a domain with a verification file; they are left for when the
  project has one. The payload is in the fragment, not a query: a fragment is never sent to a
  server, so a later `https://…/open#v1.…` fallback page would not see the label either. `v1`
  versions the payload; another version is refused with "upgrade Labely".
- **Payload** (`crates/core/src/share.rs`). The document as `doc.get` and the file have it:
  compact `serde_json` (not the pretty file form), raw deflate with `miniz_oxide` at level 10
  (already a core dependency, used by the ZPL import), base64url without padding. Everything in
  the document goes: label, elements, variables, serials, embedded assets and the attached data
  rows. Nothing is dropped, so an opened link saves byte for byte like the original; the size
  limits decide what can be shared, and data rows or pictures usually make it a file. Undo
  history and the session journal are not part of a document and never go.
- **Limits.**
  - *QR code:* at most 1370 bytes of link (`MAX_QR_BYTES`), the byte-mode capacity of a
    version 30 QR code at error correction M (137 × 137 modules). Version 40 at M holds 2331
    bytes but is hard to read with a phone from a screen. M, as the editor's default, survives
    glare and a slightly blurred photo. A test in `crates/render/src/codes.rs` encodes a
    1370-byte link with rxing and checks it is version 30, and 1371 bytes is not. Every starter
    template fits (about 480–870 bytes as links).
  - *Link:* at most 16 KiB (`MAX_LINK_BYTES`): it fits a Windows command line (32 767
    characters), an Android intent and a messenger. Over it `doc.share_link` gives no `url` and
    the frontends offer the file.
  - *Decoding* is bounded at each stage: the link at 16 KiB, the inflated JSON at 2 MiB
    (`miniz_oxide::inflate::decompress_to_vec_with_limit` counts while inflating, so a
    decompression bomb stops at the bound), then `file::from_json`, the parser and validation of
    `.labely` files (format version gate, element and label limits, unique ids). No file is
    read or written, so `Ctx::check_path` (ADR-0012) has nothing to check.
- **Commands** (`crates/core/src/commands/share.rs`).
  - `doc.share_link` (query): `doc_id`, `qr_png` → `url` (absent over the link limit), `bytes`,
    `fits_link`, `fits_qr`, `link_limit`, `qr_limit`, and with `qr_png` the QR code as a 1-bit
    PNG (`qr_png_base64`), drawn by the session's renderer at 400 dpi as a 50 mm square with a
    4 mm quiet zone. The phones show it without a QR encoder of their own.
  - `doc.open_link` (edit, standalone, not undoable): `url` → `doc_id`, `name`. A new document
    without a path, like an import; a warning says to save it. It never overwrites a file.
- **Studio** (`crates/studio/src/share.rs`). The export dialog has "Share as link" and "Share
  as QR code"; they open a share dialog with the link (Copy link) and the QR code (Save QR
  code…), or say why it does not fit. File → "Share as link" opens the same dialog, File →
  "Open link…" takes a pasted link. The scheme is registered by cargo-packager's
  `deepLinkProtocols` in `packaging/packager.json`: `CFBundleURLTypes` in the macOS app,
  `x-scheme-handler/labely` and `%U` in the Linux desktop entry, and the `labely` URL protocol
  in the Windows installer. On Windows and Linux the system starts the studio with the link as
  its argument (`labely-studio labely://…`). On macOS the link comes as a "get URL" Apple Event,
  which winit's delegate does not handle: `mac_open_url.rs` registers a handler in
  `applicationWillFinishLaunching`, so the link that launches the studio arrives as well.
- **CLI.** `labely share FILE [--qr out.png]` prints the link (and writes its QR code), and
  `labely open-link LINK -o out.labely` saves a link's label (`-` reads the link from stdin).
- **Android.** A VIEW intent filter (`labely`, host `open`) on `MainActivity`, now
  `singleTask` so a link from another app reaches the open window (`onNewIntent`). The export
  sheet has "Share as link" (`ACTION_SEND` text) and "Share as QR code" (the code shown in the
  sheet).
- **iOS.** `CFBundleURLTypes` in `Info.plist`, `.onOpenURL` for `labely` URLs, and the same two
  buttons in the export sheet (`UIActivityViewController` with the link text, the QR code in the
  sheet). `LabelLink` and `AppState.openLink` in LabelyKit; the type is not `ShareLink`, the
  name of a SwiftUI view.
- **Opening on a phone.** As with a picked file (#112), the label is saved at once as a new
  file of its own in app storage and listed on Home, since the phones save every edit and drop
  an untouched new label. An open editor is closed (and saved) only once the link opened.

## Consequences
- Two commands are added (`doc.share_link`, `doc.open_link`). `API_VERSION` stays 3, as no
  release is tagged yet; the schema hash is new.
- A label with an embedded picture is rarely under 1370 bytes, and a photo is rarely under
  16 KiB: those are shared as files. A link carries the label to anyone who gets it, data rows
  included; the user decides what to share.
- Scanning a share QR code with the phone's camera app opens the link in Labely through the
  scheme. The in-app scanner, which puts a code into a label, does not open links.
- Not run: the scheme registration of the packaged studio on macOS, Windows and Linux, the
  macOS Apple Event at launch, and opening a link from another app on a phone or simulator.
  A second studio instance starts when a link is opened while one runs on Windows and Linux;
  forwarding it to the running one is left for later.
