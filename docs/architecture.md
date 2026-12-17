# Labely architecture

Status: describes the current code; the phases are in [`roadmap.md`](roadmap.md). Decisions are
recorded in [`docs/adr/`](adr/). Conventions follow
[`prior-art.md` §4](prior-art.md#4-conventions-labely-adopts). Where this document departs from
them it says so. Protocol facts are in [`protocol.md`](protocol.md) (NIIMBOT) and
[`protocol-languages.md`](protocol-languages.md) (other vendors), models in
[`printers.md`](printers.md), and the parity target in [`feature-matrix.md`](feature-matrix.md).

## 1. Goals and non-goals

- **Goals.**
  - Free and open source (MIT OR Apache-2.0), works fully offline, no accounts, ads or telemetry.
  - One Rust engine drives every surface: GUI, CLI, MCP, Android and iOS.
  - Every document change is a named command with a JSON schema. A command is one undo step and
    returns a structured result.
  - Feature parity with the NIIMBOT desktop app 4.2.7, plus data merge, a print queue,
    multiple printers, an open JSON format, and a localised UI (§8).
- **Non-goals.**
  - Vendor cloud, vendor accounts or VIP logic.
  - Vendor firmware updates, which depend on the vendor's cloud.
  - Consumable authenticity checks.

## 2. Workspace layout

```
Cargo.toml                 workspace; edition 2024; license MIT OR Apache-2.0; Cargo.lock committed
rust-toolchain.toml        pinned stable toolchain; the MSRV is `rust-version` in Cargo.toml
crates/
  protocol/   labely-protocol    pure encode/decode, no I/O, no async (NIIMBOT, ESC/POS, Phomemo, Marklife, TSPL, ZPL)
  core/       labely-core        document model, command registry, Session, undo/redo, batch, templates, data merge, check rules
  render/     labely-render      Document → grayscale → 1-bit Bitmap1 (text, barcodes, 2D codes, images, shapes, dithering)
  transport/  labely-transport   Transport trait; ble (btleplug), USB serial, TCP, memory, callback (FFI)
  printers/   labely-printers    Driver trait, model registry (data files), device hub, FakePrinter, simulators
  mcp/        labely-mcp         rmcp server handler; Streamable HTTP (studio) + stdio (headless/bridge); POST /print (ADR-0051)
  cli/        labely-cli         binary `labely`
  studio/     labely-studio      egui app; lib target (for egui_kittest) + bin target
  ffi/        labely-ffi         UniFFI proc-macro bindings → Kotlin, Swift
  testkit/    labely-testkit     dev-only: fake renderer, fake device hub, test sessions
  i18n/       labely-i18n        Fluent bundles for studio and CLI; locales embedded (ADR-0013)
xtask/                           ci, layers, bless, schema-hash, i18n-check, bindings, xcframework, package
mobile/android/                  Kotlin + Compose shell, AppFunctions
mobile/ios/                      SwiftUI shell, App Intents
docs/                            specs, ADRs, agent docs
AGENTS.md                        how agents build, test and drive Labely
```

**Departure from prior-art §4.1.** Prior art puts thin binaries under `apps/`. Here the CLI and
studio are single crates, so the crate names match the project brief (`labely-cli`,
`labely-studio`). The studio has both a `lib` and a `bin` target, so it is still testable with
kittest.

### 2.1 Dependency layers (enforced by `cargo xtask layers`)

The exact rules are `LAYERS` and `RESTRICTED` in `xtask/src/main.rs`.

| Layer | Crates | May depend on |
|---|---|---|
| L0 | `labely-protocol`, `labely-core`, `labely-i18n` | external crates only; nothing in this workspace (all three are independent) |
| L1 | `labely-render` (→ core), `labely-transport` (no workspace deps), `labely-testkit` (→ core; dev-dependency only) | L0 |
| L2 | `labely-printers` (→ protocol, transport, render, core) | L0–L1 |
| L3 | `labely-mcp`, `labely-ffi` | L0–L2 |
| L4 | `labely-cli`, `labely-studio` | L0–L3 |

GUI crates (`egui`, `eframe`, `winit`, `muda`, `rfd`) are only allowed in `labely-studio`,
`btleplug` and `serialport` in `labely-transport`, `rmcp` in `labely-mcp`, `uniffi` in
`labely-ffi` and `fluent-bundle` in `labely-i18n`.

**Departure from prior-art §4.1 item 3.** There, transport sat above printers. Here a driver owns a
transport, so `printers` sits above `transport`. The transport stays a plain byte pipe with no
protocol knowledge.

**Dependency inversion for print and preview.** `labely-core` defines two service traits:

- `Renderer` (`render(doc, opts)` gives the 1-bit raster, `decode_codes(bitmap)` reads it back), and
- `DeviceHub` (`scan`, `connect`, `status`, `print(address, job, control)`, and more).

Both are in `core/src/services.rs`. `Session::new(services)` receives them. `print.*`, `device.*`, `render.preview` and `doc.check`
are ordinary core commands that call those traits. `labely_printers::default_services()` wires the
real implementations (`desktop_services()` adds the system fonts, `mobile_services()` the shell's
BLE), and the testkit wires fakes. The crate list stays as in the brief and core stays testable
without printers or fonts.

## 3. Core model

### 3.1 Document (`.labely`, versioned JSON; ADR-0008)

```
Document { format_version, name, label: LabelSpec, pages: Vec<Page> (usually 1), assets: Map<sha256, Asset>,
           variables: Map<name, String>, ask_at_print: Map<name, PrintPrompt> (ADR-0048),
           data: Option<DataSource>, serials: Map<name, SerialSpec>, next_id }   // data and serials: format v2, ADR-0014
LabelSpec { width_mm, height_mm, corner_radius_mm, media: Gap|BlackMark|Continuous|Transparent,
            printer_model, density, fit_length, tail }
Page { elements: Vec<Element> }        // z-order = vec order
Element { id: ElementId(u64), name, x_mm, y_mm, width_mm, height_mm, rotation_deg, locked, hidden, hide_when_empty,
          flip_h, flip_v, color: Black|Red, group, mirror,
          kind: Text|Barcode|Code2d|Image|Rect|Ellipse|Line|Table|Icon|Border }
Binding: any string property may be a template "{{column}}", "{{serial}}", "{{now:%Y-%m-%d}}";
         dates and serials are bindings, not element kinds (ADR-0014, ADR-0015);
         modifiers "{{qty:05}}", "{{name|default=x|upper|skipline}}" and Element.hide_when_empty (ADR-0049)
Fitted length: LabelSpec.fit_length {min_mm, max_mm, margin_mm} on continuous media; preview, export and
         print render each label through labely_core::fit at the length of its content (ADR-0050)
Cable tail: LabelSpec.tail {side: top|bottom|left|right, length_mm}, a blank strip inside the label size
         that wraps the cable; editors shade it, doc.check reports content in it (ADR-0054)
```

The source of truth is `core/src/document.rs`.

- Units are mm (f64) everywhere in the model. Conversion to dots happens only in `labely-render`.
- Ids are stable `u64` values, never indices.
- Assets and data rows are behind `Arc`, so cloning a snapshot is cheap.
- Image assets are content-addressed blobs embedded in the file (base64). The `.labelyz` zip for
  large ones (ADR-0008) is not implemented.

### 3.2 Commands and Session (ADR-0004)

- **Command trait.** As in prior-art §4.2: `const ID`, typed `Params`/`Output` (serde + schemars
  1.x, `deny_unknown_fields`), `CommandMeta` (label, description, menu, shortcut, `kind:
  Query|Edit|Device|Ui`, and flags such as `undoable` and `journal`), `enabled`, `run`.
- **Registration.** Commands are registered from an explicit list in `core/src/registry.rs`,
  where `Entry::in_menu(menu, shortcut)` also places them in the studio's generated menus.
  Zoom and panel toggles are studio view state, not commands. `selection.set` is the core
  `Ui` command (it is never undone or journaled).
- **Policy.** `Session` carries a `Policy` with the file roots and the print switch (ADR-0012).
  The MCP server and the studio's agent calls use a restricted policy (`Policy::agent`), which
  also refuses hidden files and Labely's app-data directory; the CLI does not.
- **Single entry point.** `Session::execute(id, params: Value) -> Envelope`. It is the only
  mutation path for the studio, CLI, MCP and FFI. The exceptions are
  `Session::adopt_unsaved`, with which the studio brings back a recovery copy (ADR-0046), and
  `Session::adopt_edit` and `Session::adopt_batch`, which take over what a command did on a
  detached copy. `execute_shared` runs a command on a session behind a mutex, and leaves it
  unlocked while a command, or a step of a batch, waits for a printer.
- **Envelope.**
  - Success: `{ok:true, result, changed, created, warnings}`.
  - Failure: `{ok:false, error:{code, message, reason?, param?, accepted?, hint?}}`, with the
    stable codes in [`docs/agents/usage.md`](agents/usage.md).
- **API version.** `API_VERSION`, with a schema-hash test that fails until the version is bumped.
- **Undo.** One `Arc<Document>` snapshot per `Edit` command (capped at `UNDO_CAP` steps).
  - Consecutive edits with the same `coalesce` key form one step: slider drags, typing and canvas
    gestures.
  - A `catch_unwind` guard restores the snapshot taken before a panicking command.
- **Batch.** `command.batch {steps, atomic=true, stop_on_error=true, label, terse}`.
  - Atomic by default: params are checked first, then the steps run, and any failure restores the
    state from before the batch. A successful batch is one undo step.
  - Later steps can use earlier results through references: `$N.path`, `$last.path` (escape `$$`).
  - Steps that cannot be rolled back are refused inside an atomic batch: device commands
    (`print.*`, `device.*`, `job.*` queue control) except those that only read, file and library
    writes (`doc.save`, `export.*`, and the `template.*`, `paper.*` and `job.history_*` writes),
    `doc.open`, `doc.close`, `history.*` and nested batches. Agents save, export and print after
    the batch instead.
  - A batch with a step that waits for a printer does not hold up the studio window or a shared
    session. A non-atomic one runs step by step, as separate calls. An atomic one runs on a
    detached copy that is taken over at its end; if a document it touched was edited or closed
    meanwhile, it fails with `cancelled` and changes nothing (ADR-0005).
  - The limits on steps and result size are `MAX_BATCH_STEPS` and `MAX_BATCH_RESULT_BYTES`.
- **Journal.** Every `journal` command is recorded as `{id, params}`. The journal gives CLI
  scripts, macros and replay tests.

### 3.3 Command catalogue

The full list is `builtin_entries()` in `core/src/registry.rs`. `labely commands` and
`command.list` print it with the schemas, and [`docs/agents/tools.md`](agents/tools.md)
describes it.

| Area | Commands |
|---|---|
| `command` | list the commands, run a batch |
| `doc` | create, open, save, close and switch documents, label settings, the check, share links |
| `element` | add, edit, arrange, group and delete elements |
| `selection`, `history` | selection, undo, redo and the journal |
| `data`, `variable` | attach a data source, bind columns, serials, variables |
| `template`, `paper` | the template library and the label paper library |
| `render`, `export` | preview of the print raster, PNG and PDF files |
| `icon`, `font`, `code`, `gs1`, `qr`, `pdf` | icons, fonts, reading codes from images, GS1 and QR content, PDF pages |
| `device`, `print`, `job` | printers and their settings, printing, the queue and the history |

### 3.4 `doc.check` rules

The command returns `[{rule, severity, element_id?, message, hint}]`. Rule ids are listed in
[`docs/agents/tools.md`](agents/tools.md#doccheck-rules). Paper size versus RFID uses the label
paper library (ADR-0020): sizes are compared when the RFID barcode is linked to a paper,
otherwise only the media type. The main rules are:

- text overflow or text auto-shrunk below 5 pt at the device dpi
- element outside the printable area or margins
- barcode or QR that does not round-trip: render at device dpi, decode with `rxing`, compare
- barcode module narrower than 2 dots, or quiet zone too small
- label size different from the paper the printer reported over RFID
- document dpi or width wider than the selected model's head
- binding that references a missing data column, or an empty value in some record
- image with low contrast after dithering
- label fitted to its content that needs more than its longest length (ADR-0050)
- element reaching into the tail of a cable label (ADR-0054)

## 4. Rendering (`labely-render`, ADR-0007)

- **Pipeline.** Document plus record → layout in mm → rasterise to 8-bit gray at the model dpi
  (`tiny-skia`) → per-element conversion to 1-bit (threshold, Floyd–Steinberg, Atkinson,
  ordered/Bayer) → `Bitmap1`.
- **Bitmap1 orientation.** `Bitmap1` is in label orientation, and the label's width is the side
  across the printhead. The printer driver fits it to the head and does not turn it, whatever
  the model's print direction ([protocol.md §7.1](protocol.md)).
- **Text.** `cosmic-text` (shaping, fallback, wrapping, auto-shrink). Bundled OFL fonts make
  goldens deterministic, and system fonts are optional. Text can be vertical (ADR-0015); curved
  text is not implemented.
- **Codes.** `rxing` encodes the codes, with Labely's own code where it falls short, and decodes
  them for the readability check. The symbologies are `Symbology1d` and `Symbology2d` in
  `core/src/document.rs` (ADR-0021, ADR-0056). Code modules are snapped to whole dots, never
  anti-aliased.
- **Images.** The `image` crate decodes PNG, JPEG, BMP and WebP. Brightness, contrast and invert
  are applied before dithering. `hayro` draws PDF pages behind the `pdf` feature (ADR-0053).
- **Output.** `Bitmap1` (packed MSB-first rows, width in dots) plus a gray preview for the
  screen. `export.png` writes the `Bitmap1`.
- **Deterministic.** The same input gives byte-identical output, which is what the golden tests
  rely on.

## 5. Printing stack

```
print.submit ─▶ PrintQueue (one worker thread) ─▶ DeviceHub ─▶ connection (one per address)
                               │  Driver (trait)          ◀── model registry entry
                               │    NiimbotDriver  StreamDriver{language}  FakePrinter
                               │  uses labely-protocol encoders
                               ▼
                             Transport (trait): Ble(btleplug) | Serial(USB CDC) | Tcp | Callback(FFI) | Memory(sim)
```

- **Transport.**
  ```
  trait Transport: Send {
      fn send(&mut self, bytes) -> Result<()>;
      fn recv(&mut self, timeout) -> Result<Option<Vec<u8>>>;   // None on timeout
      fn mtu(&self) -> usize;
      fn packet_gap(&self) -> Duration;
      fn info(&self) -> &TransportInfo;
      fn close(&mut self);
  }
  ```
  - Framing and request/reply pairing live in the driver and the protocol crate, not in the
    transport.
  - BLE chunking uses `mtu()`.
- **Driver.**
  ```
  trait Driver: Send {
      fn connect(&mut self) -> Result<Identity>;
      fn status(&mut self) -> Result<DeviceStatus>;              // with the RFID paper, if any
      fn print(&mut self, job: &PrintRequest, control: &JobControl) -> Result<PrintReport>;
      fn calibrate / settings / set_settings                     // optional
  }
  ```
  A driver owns its transport. `JobControl` carries the progress and the cancel request.
- **Model registry.** The data files are `crates/printers/models/<vendor>.json`, embedded with
  `include_str!`. One entry is one model (`Model` in `printers/src/registry.rs`), for example:
  ```json
  { "id": "niimbot.b21_pro", "vendor": "niimbot", "name": "B21 Pro", "model_codes": [785], "ble_name_prefixes": ["B21"],
    "driver": "niimbot", "task": "d110m_v4", "dpi": 300, "head_dots": 591, "max_width_mm": 50.0, "max_length_mm": 200.0,
    "media": ["gap","black_mark","continuous","transparent"], "print_direction": "top", "density": {"min":1,"max":5,"default":3},
    "rfid": true, "transports": ["ble","usb"], "gray": true }
  ```
  The model code (PrinterInfo 0x40, type 8) is authoritative and the BLE name only filters scans ([printers.md](printers.md#how-models-are-identified)). `task` names the print sequence, or is `auto` (picked from the protocol version); see ADR-0035, ADR-0036 and protocol.md §5.2.
  Printers of other vendors do not report a model. `driver` and `task` pick their language ([protocol-languages.md](protocol-languages.md)), and the model comes from the BLE name or from `?model=<id>` on the address (ADR-0037).
- **FakePrinter.** The address `fake:<dir>` writes each page as `<dir>/job-NNNN/page-NN.png` plus
  a `job.json` (model, density, copies, media), for tests and demos. Numbers already taken by
  earlier runs are skipped, and a link in place of its output is refused.
- **Simulator.** `labely-printers::sim` is a stateful NIIMBOT protocol simulator on top of
  `labely-transport::memory`. It answers handshake, status and RFID, models the B21 Pro
  quirks, and reassembles the raster, so driver tests run real byte streams without hardware
  (`sim:<model id>` address). It lives in `printers`, not `transport`, because it needs the
  protocol crate. `labely-printers::stream_sim` does the same for the stream languages of the
  other vendors.
- **Queue and multiple printers.** The hub keeps one connection per address, so several printers
  can be connected. `PrintQueue` (`core/src/jobs.rs`, ADR-0019) is one queue for all of them: one
  worker thread sends the jobs in order. Pages are rendered when the driver asks for them. A
  `JobObserver` is told about every change (ADR-0031); otherwise frontends read `job.get`.

## 6. BLE placement (ADR-0006)

- **Desktop and CLI.** `labely-transport::ble` uses btleplug (CoreBluetooth, WinRT, BlueZ).
- **Android and iOS.** BLE lives in the native shell (Kotlin `BluetoothGatt`, Swift
  CoreBluetooth). It implements the UniFFI callbacks `NativeBle { scan, connect }` and
  `NativeBleLink { write, mtu, name, disconnect }`, and pushes notifications into a `BleNotifySink`.
  `labely-transport::callback` adapts them to `Transport`, and `Hub::with_native_ble` routes
  `ble:` addresses through them (ADR-0025).
- **Why.** btleplug on Android needs JNI class-loader setup, R8 keep rules and bundled Java
  classes, and has open MTU issues (#503, #504). Native BLE keeps permissions and the background
  lifecycle on the platform's terms, and the protocol stays in Rust.

## 7. Frontends

- **CLI (`labely`, clap).** `labely --help` lists every subcommand and flag. The main ones:
  - `labely run [<file>] --cmd <id> --params <json>`
  - `labely run --script steps.json`
  - `labely commands`
  - `labely render <file> -o out.png [--record N]`
  - `labely check <file>`
  - `labely export <file> -o out.pdf|out.png [--data x.csv] [--sheet a4|letter|custom --rows N
    --columns N --margin-top MM --margin-left MM --gap-x MM --gap-y MM --start CELL]`: with
    `--sheet` the labels of a PDF are multi-up on sheets (ADR-0052)
  - `labely print <file> --printer <ble:ID|usb:PORT|tcp:HOST[:PORT]|sim:MODEL|fake:DIR> [--data x.csv]` (`--data -` reads CSV from stdin)
  - `labely watch <dir> --template <file> --printer <address> [--once]`: prints each data file
    dropped into the folder, then moves it to `done` or `failed` (ADR-0051,
    [automation.md](automation.md))
  - `labely devices`, `labely models`, `labely status --printer <address>`
  - `labely share <file>`, `labely open-link <url> -o <file>` (ADR-0057)
  - `labely mcp [--headless|--connect]`

  Output is JSON envelopes with `--json`, or human-readable text otherwise.
- **MCP (`labely-mcp`, rmcp; ADR-0005).**
  - **Studio:** Streamable HTTP on `127.0.0.1:7878/mcp`, loopback only. It checks `Origin`
    and `Host`, requires a bearer token from `<app-data>/mcp-connection.json` (mode 0600 on
    Unix), and can be turned off. `POST /print` on the same listener, behind the same guard, prints a
    template with data in one call, in a session of its own (ADR-0051).
  - **`labely mcp` (stdio):** forwards to the running studio if one is listening, otherwise it
    serves an in-process headless Session.
  - **Tools:** `command_list`, `command_run`, `command_batch`, `document_get`, `document_new`,
    `document_open`, `document_save`, `render_preview` (an `image/png` of the print raster plus
    dims and dpi), `check`, `device_list`, `device_status`, `print`, `undo`, `redo`.
  - **Gating:** printing from an agent is off until the user allows it in the studio, or
    headless mode runs with `--allow-print`. File access is limited to the folders chosen in the
    studio or given with `--root`.
- **Studio (`labely-studio`, egui/eframe).**
  - **State:** `LabelyApp` holds the session and the view state (`UiState`). Panels read the
    session directly; the canvas shows an anti-aliased render, and the preview window shows the
    exact print raster.
  - **Edits:** every edit goes through `app.run(id, params)`. MCP calls reach the UI thread over a
    channel with a deadline and are deferred while a gesture or dialog is open. Those that
    wait for a printer (`CommandMeta::detached`) then run off the UI thread, without a deadline;
    so do batches with such steps.
  - **Printer I/O:** everything the user asks of a printer (scan, connect, disconnect, status,
    paper detection, settings, calibration) runs the same `device.*` commands on a worker
    thread (`devices.rs`); the frame loop polls for the result.
  - **Other slow work:** exports, PDF pages and pasted images also run on a worker thread, with
    a detached session (`work.rs`), one of a kind at a time. The result goes to the document it
    was started for, or is dropped when that is closed.
  - **Autosave:** unsaved documents are copied to `<app-data>/recovery/` 3 s after a change,
    on a writer thread (`recovery.rs`), and removed when saved, discarded or on a clean quit.
    After a crash the next start offers to restore them (ADR-0046).
  - **Quit:** closing the window, the Quit menu item and, on macOS, a quit from the system
    (the Dock's Quit, logout, shutdown; `mac_terminate.rs`, ADR-0047) ask about each unsaved
    document and then about unfinished print jobs. A running export is never cut off: the
    window closes once it is written, and stays open when it fails. "Cancel" keeps the studio
    and cancels a logout.
  - **Layout:** a home screen, and an editor with document tabs, toolbar, left rail, canvas and
    inspector (`home.rs`, `shell.rs`, `inspector.rs`).
  - **Generated UI:** menus and shortcuts come from `CommandMeta`.
  - **Tests:** egui_kittest interaction tests through the AccessKit tree, without image
    snapshots, because CI runners have no GPU.
- **FFI (`labely-ffi`, UniFFI, proc-macro mode).**
  - **Object:** `LabelyEngine` with `execute(id, params_json) -> envelope_json`,
    `commands_json()`, `render_png(doc_id, dpi, page)`, `set_allow_print` and `set_events`, which
    sets the `DeviceEvents` callback for printer and job changes (ADR-0025, ADR-0031).
  - **BLE:** the `NativeBle` and `NativeBleLink` callbacks for native BLE.
  - **Bindings:** generated Kotlin and Swift by `cargo xtask bindings`, not committed.
- **Android shell** (Kotlin, Compose; versions in `mobile/android/gradle/libs.versions.toml`).
  - **Scope:** UI and platform glue only. App minSdk is 26.
  - **AppFunctions (`androidx.appfunctions`, Android 16 / API 36+, behind
    `@RequiresApi(36)`):** `createLabelFromText`, `createLabelFromTemplate`, `listTemplates`,
    `listPrinters`, `getPrinterStatus`, `printLabel`. Each one maps 1:1 onto a command or batch
    through `LabelyEngine.execute` (ADR-0011).
- **iOS shell** (SwiftUI, min iOS 18).
  - **App Intents:** the same six intents, with `AppEntity` for labels, templates and printers
    and `AppShortcutsProvider`, all mapped onto `execute` through `LabelyKit.Assistant`
    (ADR-0033).
  - **Later:** `LongRunningIntent` for printing once the app targets iOS 27.

## 8. Localisation (ADR-0009)

- **Rust strings:** Fluent (`fluent-bundle`) for the studio and CLI messages, in
  `crates/i18n/locales/<code>/*.ftl`. The locales are listed in
  [`docs/i18n/README.md`](i18n/README.md).
- **Error messages:** command error messages are English and stable for agents. Frontends show
  a localised title for the error code next to them (`I18n::error_title`, ADR-0013).
- **Mobile:** the shells use platform string resources. `xtask i18n-check` checks
  that every locale has the same keys as English across all three sets.

## 9. Quality and CI

- **Static checks:** `cargo xtask ci` runs fmt, the layers and i18n checks, and clippy with `-D
  warnings` (default, all and no `pdf` feature) before the tests.
- **Lints:** `unsafe_code` is denied except in `labely-ffi` (the UniFFI scaffolding) and the
  studio's macOS modules `mac_open_url.rs` and `mac_terminate.rs`. Library crates deny `unwrap`,
  `expect` and `panic`.
- **Tests:**
  - unit tests per crate
  - `tests/it` integration tests
  - golden 1-bit PNGs (exact comparison; refresh with `cargo xtask bless`)
  - byte goldens of the protocol encoders, and property tests of the decoders (`proptest`)
  - printing through the drivers to the simulators
  - schema snapshots with `insta`, and the schema hash pinned with `API_VERSION`
  - kittest UI tests
- **GitHub Actions:** `cargo xtask ci` on macOS, Linux and Windows; Android (cargo-ndk) and iOS
  builds with their tests; `cargo deny`; tag-triggered releases ([releasing.md](releasing.md)).
- **Dependency versions:** in `[workspace.dependencies]` of `Cargo.toml` and in the crate
  manifests, with the exact ones in `Cargo.lock`. Check for the newest stable version online
  when you add a crate.

## 10. Security and privacy

- **Network:** none except loopback MCP and the user's printers. No update checks and no
  telemetry.
- **MCP:** loopback bind, `Origin` and `Host` checks, bearer token, print gating,
  file-root gating.
- **Parsing:** protocol decoders are bounded and property-tested. File imports have size limits.

## 11. Risks

| Risk | Mitigation |
|---|---|
| Some protocol details are not confirmed on hardware | They are marked UNCERTAIN, with the open questions, in [protocol.md](protocol.md); the simulators cover the known variants |
| AppFunctions is a release candidate and needs API 36 | Isolated in one Android package behind `@RequiresApi(36)` |
| Text-rendering differences between platforms break goldens | Bundled fonts only in goldens; cosmic-text configured with no system fallback in tests |
