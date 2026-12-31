# Labely

Free, open-source label printing for NIIMBOT and other thermal label printers.
Works fully offline, with no accounts, ads or telemetry.

One Rust engine drives every surface: a desktop editor (studio), a command-line tool, an MCP
server for AI agents, and Android and iOS apps.

There are no packaged releases yet: [build it from source](#build-from-source), then try the
[quick start](#quick-start), which needs no printer.

## Features

**Design**

- Text, barcodes, 2D codes, images, tables, icons, shapes and lines, with undo and redo for
  every change. In the studio, paste an image from the clipboard or drop image, label and data
  files on the window.
- 17 barcode and 6 2D symbologies, among them ITF-14 with bearer bars, MSI, GS1-128, GS1
  DataMatrix and GS1 QR. A GS1 helper checks lengths, check digits and dates; a content helper
  writes Wi-Fi, contact, e-mail, phone, SMS and link codes with the right escaping.
- 51 starter templates by category, listed by fit to the loaded roll.
- PDF pages as images, with a page picker and a crop: cut the shipping label out of an A4 PDF
  and print it on a roll.

**Data**

- Merge from CSV and spreadsheets (`.csv`, `.tsv`, `.xlsx`, `.xls`, `.ods`), with scan-to-print
  record lookup. Serial numbers count in decimal, hex or letters and can restart on every record.
- Address labels from a vCard file (`.vcf`) or, on the phones, from contacts picked with the
  system picker, with a starter template bound to their columns.
- Modifiers for optional data: a default value, number padding and decimals, upper and lower
  case, lines dropped when empty, and elements hidden when their data is empty.
- Variables asked for at print time and used for that print only.

**Printing**

- Print queue and history, multiple printers, copies (also per record, from a column), density,
  offset, mirror, 180° rotation, and cut options for printers with a cutter.
- A check before printing that reports printing problems.
- Continuous rolls: each label is as long as its content, between a shortest and a longest
  length, with a margin after the content.
- 16-level grayscale (B1 Pro, B2 Pro, B21 Pro) and red/black two-colour printing.
- Operator mode: a screen with the preview, the fields to fill in, the count and Print, and no
  way to change the design by accident (`labely-studio --print-mode FILE`).
- Automation without code: a watch folder that prints every data file dropped into it, and a
  token-protected local HTTP endpoint (`POST /print`) in the studio.

**Files and sharing**

- An open JSON document format (`.labely`). Unsaved documents are autosaved and offered again
  after a crash.
- Export to PDF and PNG, also multi-up on A4 or Letter sticker sheets for an office printer.
- Opens NiimBlue JSON labels and a subset of ZPL.
- Share a label as a `labely://` link or its QR code, with no server: the link carries the whole
  label. A label with pictures is usually too large and is shared as a file.
- On Android, share a picture from another app to start a label with it, and open `.labely`
  files from a file manager or a chat app ("Open with").

The UI is in English, German, Spanish, French, Hungarian, Italian, Dutch, Polish, Brazilian
Portuguese and Russian.

## Screenshots

The desktop studio:

| | |
|---|---|
| ![Home page with quick sizes and starter templates](docs/screenshots/home.png) | ![Template library with a selected starter template](docs/screenshots/templates.png) |
| Start from a blank label, a template or a data file. | 51 starter templates and your own folders. |
| ![Editor with bound data columns and the records table](docs/screenshots/editor.png) | ![Print dialog with a preview of the label as printed](docs/screenshots/print.png) |
| Bind spreadsheet columns to texts and codes: one label per row. | Preview each record as it reaches the paper, then print. |

The Android app, on the same engine:

<p>
  <img src="docs/screenshots/android-templates.png" width="24%" alt="Android: template library">
  <img src="docs/screenshots/android-editor.png" width="24%" alt="Android: label editor with a selected text">
  <img src="docs/screenshots/android-print.png" width="24%" alt="Android: print sheet with a preview">
  <img src="docs/screenshots/android-printers.png" width="24%" alt="Android: connected printer with battery and paper status">
</p>

## Printers

- **NIIMBOT** (B1, B21, B21 Pro, B3S, D11, D110 and more) over Bluetooth LE and USB.
- **Other vendors:** Phomemo, Marklife, generic ESC/POS, TSPL and ZPL printers, also over TCP.

So far only the B21 Pro has been tried on real hardware, from the desktop and from an Android
phone. The other models, grayscale and two-colour printing have run only on the built-in
simulators, and the iOS app has not printed from an iPhone yet. The open checks are in
[docs/roadmap.md](docs/roadmap.md).

`labely models` lists every known model. For the details, see
[docs/printers.md](docs/printers.md) (NIIMBOT) and
[docs/protocol-languages.md](docs/protocol-languages.md) (other vendors).

## Build from source

You need [rustup](https://rustup.rs); it installs the toolchain pinned in
`rust-toolchain.toml`. On Debian or Ubuntu, install the system libraries first:

```sh
sudo apt-get install libdbus-1-dev libudev-dev pkg-config libxkbcommon-dev libwayland-dev
```

Then, on macOS, Windows or Linux:

```sh
git clone https://github.com/jablonkai/Labely.git
cd Labely
cargo run -p labely-studio --release      # the desktop editor
cargo install --locked --path crates/cli  # the `labely` command-line tool
```

To build the mobile apps, see [mobile/android/README.md](mobile/android/README.md) and
[mobile/ios/README.md](mobile/ios/README.md).

## Quick start

Render the example label to a PNG:

```console
$ labely render examples/hello-b21pro.labely -o hello.png
wrote hello.png (591×354 dots at 300 dpi)
```

Print it on the simulator, with no printer at hand:

```console
$ labely print examples/hello-b21pro.labely -p sim:niimbot.b21_pro --copies 2
{
  "address": "sim:niimbot.b21_pro",
  "copies": 2,
  "density": 3,
  "dpi": 300,
  "duration_ms": 14,
  "job_id": "job-1",
  "labels": 1,
  "pages_printed": 2,
  "state": "done"
}
```

For a real printer, find its address with `labely devices` and pass that to `-p` instead.

## Command line

```sh
# Printers
labely devices                          # find printers (Bluetooth and USB)
labely status -p ble:<id>               # battery, lid, loaded labels
labely models                           # every known printer model

# Print
labely print label.labely -p usb:/dev/cu.usbmodem1 --data names.csv --records 1-10
labely print badge.labely -p ble:<id> --var "name=Ada Lovelace"
labely watch inbox/ --template badge.labely -p ble:<id>   # print files dropped in inbox/

# Check, export and share
labely check label.labely               # report printing problems
labely export label.labely -o labels.pdf --data names.csv
labely export label.labely -o sheet.pdf --data names.csv --sheet a4 --rows 7 --columns 3 --start 4
labely share label.labely --qr label-qr.png             # print a labely:// link, write its QR code
labely open-link 'labely://open#v1.…' -o label.labely   # save a shared label

# Anything else: run any engine command
labely commands                         # list the commands; --json adds their schemas
labely run label.labely --cmd <command> --params '{…}' --save
```

A printer address (`-p`) is one of:

| Address | Printer |
|---|---|
| `ble:<id>` | Bluetooth LE |
| `usb:<port>` | USB serial port |
| `tcp:<host>[:<port>]` | network |
| `sim:<model>` | simulator; `<model>` is an id from `labely models`, such as `niimbot.b21_pro` |
| `fake:<dir>` | writes the pages as PNGs into a directory |

Add `?model=<id>` for printers that are not NIIMBOT.

- `--data -` reads CSV from standard input.
- `labely export --sheet a4|letter|custom` puts the labels on sheets at their true size.
  `--start` skips the used cells of a partly used sheet; margins and gaps are in mm.
- Every command has `--help` with all its options, and `--json` prints raw JSON envelopes.
- Messages follow the system language; `LABELY_LANG=en` overrides it.

`labely watch` and the studio's `POST /print` endpoint are described in
[docs/automation.md](docs/automation.md).

## AI agents (MCP)

Labely exposes its whole command registry over MCP. Add it to an MCP client such as Claude Code,
Claude Desktop or Cursor:

```json
{ "mcpServers": { "labely": { "command": "labely", "args": ["mcp"] } } }
```

When the studio is running, the agent's changes appear live in it; otherwise the server runs
headless. Agents can print only when you allow it. See [AGENTS.md](AGENTS.md) and
[docs/agents/](docs/agents/usage.md).

## Development

```sh
cargo xtask ci    # fmt, layer check, i18n check, clippy and tests
```

- [docs/architecture.md](docs/architecture.md): crates and design.
- [docs/adr/](docs/adr/): architecture decisions.
- [docs/roadmap.md](docs/roadmap.md): phases and plans.
- [docs/releasing.md](docs/releasing.md): how a tag releases.

Labely is a clean-room implementation and is not affiliated with NIIMBOT or any other printer
vendor.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
