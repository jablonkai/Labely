# Roadmap

Each phase ends with a green build (fmt, clippy `-D warnings`, tests), a short summary, and a stop
for approval. Plan tags in [`feature-matrix.md`](feature-matrix.md) (Ph1–Ph6) refer to these phases.

## Phase 0: Research (this phase)

- **Deliverables:**
  - `docs/prior-art.md`
  - `docs/feature-matrix.md`
  - `docs/protocol.md`
  - `docs/printers.md`
  - `docs/architecture.md`
  - this roadmap
  - ADRs 0001–0011
- **No product code.**

## Phase 1: Engine + CLI, real print on B21 Pro

1. **Workspace scaffold:** workspace, `rust-toolchain.toml`, licences (MIT + Apache-2.0 files),
   `xtask` (ci, layers, bless), GitHub Actions CI on macOS, Linux and Windows.
2. **`labely-protocol`:** NIIMBOT framing, command builders and parsers, row encoding (0x84 blank,
   0x85 bitmap; no 0x83), status and RFID parsing.
   - Byte-golden tests.
   - Fuzz target.
3. **Fixture capture:** the user records a PacketLogger (.pklg) trace of the vendor app printing to
   the B21 Pro. We observe behaviour only.
   - `labely capture` normalises the trace into `fixtures/niimbot/b21_pro/*.json`.
   - Decoder tests run against those fixtures.
   - The open questions at the end of protocol.md and printers.md are resolved.
4. **`labely-core`:**
   - `Document`, the `.labely` v1 format, the Command trait and registry, `Session::execute`, the
     envelope.
   - Snapshot undo, `command.batch` with references.
   - About 15 commands: doc, text, barcode, QR, image, shape, line, set_props, move, delete, undo,
     redo.
5. **`labely-render`:** tiny-skia + cosmic-text + rxing; threshold and Floyd–Steinberg dithering;
   golden 1-bit PNG tests at 203 and 300 dpi.
6. **`labely-transport`:** btleplug BLE, serialport USB CDC, the sim transport.
7. **`labely-printers`:** Driver trait, JSON model registry (all NIIMBOT models from printers.md),
   `NiimbotDriver`, `FakePrinter`, single-printer `DeviceHub`.
8. **`labely-cli`:** `run`, `commands`, `render`, `check` (basic), `print`, `devices`.
9. **Exit criteria:**
   - `labely print sample.labely --printer ble:<name>` and `--printer usb:…` both print a correct
     label on your B21 Pro: correct size, density and orientation, with text, Code128 and QR.
   - Printing the same file to FakePrinter matches the golden PNG.

## Phase 2: Command registry + MCP + studio MVP

- **Full command surface:** schemas, `API_VERSION` and schema-hash test, journal and scripts,
  `doc.check` with all rules in architecture §3.4.
- **`labely-mcp`:** stdio headless and bridge modes; Streamable HTTP inside the studio;
  `render_preview`, `check`, print gating.
- **`labely-studio` MVP:** open, edit and save; canvas with select, move, resize and rotate;
  properties panel; layers; undo; preview; print dialog; printer panel. Everything goes through
  `app.run`.
- **Docs and i18n:** AGENTS.md and `docs/agents/` (usage, tool catalogue, batch examples); EN/HU
  Fluent setup.
- **Exit criteria:**
  - An agent builds a label through MCP (batch with `$0.id` references), previews it, checks it and
    prints it to FakePrinter.
  - The same works in the open studio, live.

## Phase 3: Editor, templates and batch printing to parity

- **Elements:** all element types and properties from the feature matrix (tables, date/time,
  serial, icons, borders, vertical and curved text, rich text).
- **Editor:** align, distribute, group, lock, snapping, grids, shortcuts.
- **Data:** CSV and XLSX sources (calamine) with field binding, variables, serial numbers, record
  ranges.
- **Printing:** print queue. Printing to several printers at once moved to later (ADR-0019).
- **Templates:** an original starter set, local library and folders, import and export (PNG, PDF,
  `.labely`, image import, multi-image batch).
- **Device:** label paper database (local), RFID paper auto-match, calibration, and device settings
  where the protocol supports them.
- **Exit criteria:** every Ph1–Ph3 row in the feature matrix is done or has a stated reason.

### Phase 3 progress

Phase 3 lands in slices, one pull request each.

| Slice | Scope | Status |
|---|---|---|
| 3.1 Data | CSV/XLSX sources, column binding, serial counters, record ranges, copies per record, studio data panel, CLI `--data`/`--record` (ADR-0014, format v2, API 3) | done |
| 3.2a Elements | date/time bindings, flip, vertical text, Insert → Date/Time/Serial (ADR-0015) | done |
| 3.2b Elements | tables, borders, bundled icons, reading codes from images (ADR-0016) | done |
| 3.3 Editor | align, distribute, group, lock, snapping, grid, shortcuts, label colour (ADR-0017) | done |
| 3.4 Templates | starter set, local library and folders, PNG/PDF export, image and multi-image import (ADR-0018) | done |
| 3.5a Printing | print queue (pause, resume, cancel), local print history with reopen (ADR-0019) | done |
| 3.5b Device | label paper library, RFID barcode links and detection, calibration, auto-off and sound settings (ADR-0020) | done |
| 3.6a Print and codes | print offset, mirror, 180° output direction; Code 128 A/B/C and GS1-128 (ADR-0021) | done |
| 3.6b Shell | document tabs, recent files, rulers, printable-area overlay, rotate paper, clipboard, inch units (ADR-0022) | done |
| 3.6c Text and data | grow-to-fit text, max-length guard, font picker, drag-to-bind and element from column, rich text spans, image crop, linked mirror copies | done (ADR-0023) |
| 3.7 Close-out | exit audit; BLE write fix, firmware/hardware/serial, justify, font files, Save As, marquee, line style, table cell controls, element palette, copies column and print preview, XLSX sheet picker, printer status, connect tips, saved language and label colour; every remaining gap has a reason in the feature matrix | done (ADR-0024) |

## Phase 4: Android shell + AppFunctions

- UniFFI Kotlin bindings, cargo-ndk builds, native BLE via `NativeBleLink`, Compose UI (editor,
  templates, print).
- AppFunctions subset (ADR-0011). The API version is re-verified at the start of the phase.
- **Exit criteria:** printing from a phone to the B21 Pro, and AppFunctions tested with
  `appfunctions-testing`.

### Phase 4 progress

Phase 4 lands in slices, one pull request each (ADR-0025).

| Slice | Scope | Status |
|---|---|---|
| 4.1 FFI | `labely-ffi` (`LabelyEngine`, `NativeBle`/`NativeBleLink` callbacks), `NativeBleHost` in the hub, `SimBleHost`, `cargo xtask bindings` | done (ADR-0025) |
| 4.2 Android build | `mobile/android` Gradle project, cargo-ndk builds, generated bindings, smoke instrumented test, CI job | done (ADR-0026) |
| 4.3 Android UI and BLE | Kotlin `BluetoothGatt` `NativeBle`, permissions, Compose editor, templates and print after `design/labely-mobile.figcraft` | done (ADR-0027) |
| 4.4 AppFunctions | the six functions of ADR-0011, print consent, `appfunctions-testing` | done (ADR-0028) |
| 4.5 Close-out | print from a phone to the B21 Pro; exit audit; scan and permission tests; editor commit on keyboard hide; deferred items given reasons | done (ADR-0029) |

## Phase 5: iOS shell + App Intents

- UniFFI Swift bindings (XCFramework), CoreBluetooth `NativeBleLink`, SwiftUI UI, App Intents and
  App Shortcuts.
- Device-event callback (printer state pushed to the shell) for both shells, replacing polling
  (ADR-0029).
- **Exit criteria:** printing from an iPhone to the B21 Pro; the intents run from Shortcuts.

### Phase 5 progress

Phase 5 lands in slices, one pull request each (ADR-0030).

| Slice | Scope | Status |
|---|---|---|
| 5.1 iOS build | staticlib, `cargo xtask xcframework`, `mobile/ios/LabelyFFI` Swift package, Swift smoke tests, CI job | done (ADR-0030) |
| 5.2 Device events | `DeviceEvents` callback pushing printer and job state; Android drops polling | done (ADR-0031) |
| 5.3 iOS UI and BLE | Xcode app, CoreBluetooth `NativeBle`, SwiftUI screens after `design/labely-mobile.figcraft` | done (ADR-0032) |
| 5.4 App Intents | the six functions under the Android names, App Shortcuts, print consent | done (ADR-0033) |
| 5.5 Close-out | print from an iPhone to the B21 Pro; intents from Shortcuts; exit audit | exit audit done (ADR-0034); the iPhone checks are open |

## Phase 6: More models and vendors, packaging, releases

- **More printers:** remaining NIIMBOT variants (colour and two-colour, cutter models), then
  Phomemo, Marklife, generic ESC/POS, TSPL and ZPL drivers.
  - Each new model is a registry entry plus protocol tests.
- **Packaging:** cargo-dist for the CLI; signed and notarised macOS app, Windows MSI, Linux
  AppImage/deb (ADR at phase start); Play and App Store builds; tag-driven release workflow with
  SHA256SUMS.

### Phase 6 progress

Phase 6 lands in slices, one pull request each (ADR-0035, ADR-0036, ADR-0037, ADR-0038, ADR-0039). The three Phase 5 hardware checks
(ADR-0034) are still open.

| Slice | Scope | Status |
|---|---|---|
| 6.1 Print tasks | the four missing NIIMBOT tasks (D11_V1, B21_V1, B21_L2B, H1S); every registered model prints on the simulator; shared model codes | done (ADR-0035) |
| 6.2 NIIMBOT variants | two-colour (0x8A) and grayscale (0x8D) rows, cut fields and half-cut, the nine OSS-only models; driver side only, on the simulator | done (ADR-0036); the editor colour is in (#45); the cut options are in the print request and the print dialogs; no NIIMBOT model is marked with a cutter yet |
| 6.3 Other vendors | Phomemo, Marklife, generic ESC/POS, TSPL and ZPL drivers; TCP transport; on the simulator | done (ADR-0037); nothing ran on hardware; the mobile BLE link for Phomemo and Marklife, USB printer class and the Marklife P50 are open; the model picker for `usb:` and `tcp:` is in the studio and the mobile shells |
| 6.4 Desktop packaging | cargo-dist for the CLI; signed and notarised macOS app, Windows MSI, Linux AppImage and deb | done (ADR-0038); only the macOS packages were built, unsigned; the MSI, AppImage, deb and a Developer ID signature with notarisation are open until CI and the certificates are there |
| 6.5 Store builds and releases | Play and App Store builds; tag-driven release workflow with SHA256SUMS | done (ADR-0039); no workflow has run and nothing is signed or in a store; the certificates, the store listings, the store uploads and a public repository are open |
| 6.6 Close-out | exit audit; the open hardware checks | exit audit done (ADR-0040); no hardware check ran: the three iPhone checks and a B21 Pro print after the Phase 6 driver changes are open |

## Later (after Phase 6)

Ideas parked until everything above is done.

- **Printer follow-ups from Phase 6** (ADR-0040). Each needs hardware that is not here yet.
  - Two-colour and gray printing are in code but have not printed on hardware: element
    `color` red on the B21-C2B, as a red plane (#45), and `print.submit` `grayscale` on the
    B1 Pro, B2 Pro and B21 Pro (#40).
  - Cut options are in code: `print.submit` `cut` and the print dialogs. Open: which NIIMBOT
    models have a cutter (none is marked), the half-cut depth and the cut position.
  - Mobile BLE link for Phomemo and Marklife, the USB printer class and the Marklife P50.
    The model picker for `usb:` and `tcp:` is in code; no such printer was here to try it.
  - C1 tube printing, speed and print mode.
  - The length fitted to the content on continuous media (ADR-0050, #214) is in code and has
    run on the simulators only: no continuous-roll printer (ESC/POS, TSPL, Phomemo) was here.
    Open: that each printer feeds exactly the rows it gets, and the shortest label it takes.
  - The watch folder (`labely watch`) and the studio's `POST /print` (ADR-0051, #215) are in
    code and have printed on the simulator and the fake printer only. Open: a run on a real
    printer that goes to sleep between files, and the tests on Windows outside CI.
  - The PDF export multi-up on A4, Letter and custom sheets (ADR-0052, #216) is in code and
    its files were read back in the tests. Open: a sheet printed on an office printer.
  - PDF page import with a crop (ADR-0053, #217) is in code on every frontend, rasterised by
    `hayro`. Open: a carrier's real label PDFs, the import sheets on a phone, and the first
    Linux and Windows builds, which CI makes.
  - Cable labels with a tail (ADR-0054, #218) are in code on every frontend. Open: printing on
    real cable stock with a tail, a paper library entry with a tail, and keeping NiimBlue's
    `tailLength` on import (#227).
  - Address labels from vCard files and contacts (ADR-0055, #219) are in code on every
    frontend. Open: real exports from Apple Contacts, Google Contacts and Android, and the
    contact pickers on a phone (Android 17 and an older Android, iOS).
  - Share a label as a `labely://` link or QR code (ADR-0057, #221) is in code on every
    frontend. Open: the scheme registered by the packaged studio on macOS, Windows and Linux,
    a link opened from a messenger on a phone, and https app links, which need a domain.
  - Operator mode, a label opened for printing with editing locked (ADR-0058, #222), is in
    code on every frontend. Open: the operator screens on a phone, and opening a `labely://`
    link in it.

- **Mobile parity.** Done in code on Android and iOS (ADR-0042): data merge, the barcode
  screen, export, printer settings, pinch zoom, resize handles and images. Nothing ran on a
  phone or a simulator yet; the hand checks are open.

- **Smarter RFID paper detection.** The tag has no size (protocol.md §10), so an unknown roll
  is linked to a paper once by hand (ADR-0020).
  - Done (ADR-0041): an optional setting applies a recognised paper instead of offering "Use",
    and `builtin.json` has an RFID barcode → paper table. The table is empty until rolls we
    own are read.
  - Measuring the label with the printer (0x59/0x5A). UNCERTAIN; needs testing on the B21 Pro.
