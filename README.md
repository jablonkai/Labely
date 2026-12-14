# Labely

Free, open-source label printing for NIIMBOT and other thermal label printers.
Works fully offline, with no accounts, ads or telemetry.

One Rust engine drives every surface: a desktop editor (studio), a command-line tool, an MCP
server for AI agents, and Android and iOS apps.

## Features

- Label editor with text, barcodes, QR and other 2D codes, images, tables, icons, shapes and
  lines. In the studio, paste an image from the clipboard or drop image, label and data files
  on the window.
- 17 barcode and 6 2D symbologies, among them ITF-14 with bearer bars, MSI, GS1-128, GS1
  DataMatrix and GS1 QR, with a GS1 application-identifier helper that checks lengths, check
  digits and dates, and a content helper that writes Wi-Fi, contact, e-mail, phone, SMS and
  link codes with the right escaping.
- Data merge from CSV and spreadsheets (`.csv`, `.tsv`, `.xlsx`, `.xls`, `.ods`), serial
  numbers in decimal, hex or letters that can restart on every record, and scan-to-print
  record lookup.
- Address labels from contacts: a vCard file (`.vcf`) or, on the phones, contacts picked
  with the system picker, with an address starter template bound to their columns.
- Binding modifiers for optional data: a default value, number padding and decimals, upper
  and lower case, lines dropped when empty, and elements hidden when their data is empty.
- Variables asked for at print time: the print dialog shows a field for each, and the value
  is used for that print only (`--var name=value` on the command line).
- Open for printing: an operator screen with the preview, the fields to fill in, the count
  and Print, and no way to change the design by accident (`labely-studio --print-mode FILE`).
- Labels on a continuous roll as long as their content: each label of a merge is fed at its
  own length, between a shortest and a longest length, with a margin after the content.
- Print queue and history, multiple printers, copies (also per record, from a column),
  density, offset, mirror, 180° rotation and cut options for printers with a cutter.
- A check before printing that reports printing problems.
- 16-level grayscale (B1 Pro, B2 Pro, B21 Pro) and red/black two-colour printing.
- 51 starter templates by category, listed by fit to the loaded roll.
- Automation without code: a watch folder that prints every data file dropped into it, and a
  token-protected local HTTP endpoint (`POST /print`) in the studio.
- Export to PDF and PNG, also multi-up on A4 or Letter sticker sheets for an office printer.
  Opens NiimBlue JSON labels and a subset of ZPL.
- PDF pages as images, with a page picker and a crop: cut the shipping label out of an A4 PDF
  and print it on a roll.
- An open JSON document format (`.labely`), with undo and redo for every change.
- Share a label as a `labely://` link or its QR code, with no server: the link carries the
  whole label and opens it in Labely on another computer or phone. A label with pictures
  is usually too large and is shared as a file.
- On Android, share a picture from another app to start a label with it, and open `.labely`
  files from a file manager or a chat app ("Open with").
- Unsaved documents are autosaved and offered again after a crash.
- UI in English, German, Spanish, French, Hungarian, Italian, Dutch, Polish, Brazilian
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

See [docs/printers.md](docs/printers.md) and [docs/protocol-languages.md](docs/protocol-languages.md).
`labely models` lists every known model.

There are no packaged releases yet, so build Labely from source.

## Build from source

The toolchain is pinned in `rust-toolchain.toml`; [rustup](https://rustup.rs) installs it.

```sh
cargo run -p labely-studio --release    # desktop editor
cargo install --path crates/cli         # the `labely` command-line tool
```

Mobile apps: [mobile/android/README.md](mobile/android/README.md) and
[mobile/ios/README.md](mobile/ios/README.md).

## Command line

```sh
labely devices                                   # find printers (Bluetooth and USB)
labely status  -p ble:<id>                       # battery, lid, loaded labels
labely render  examples/hello-b21pro.labely -o hello.png
labely print   examples/hello-b21pro.labely -p ble:<id> --copies 2
labely print   label.labely -p usb:/dev/cu.usbmodem1 --data names.csv --records 1-10
labely export  label.labely -o labels.pdf --data names.csv
labely export  label.labely -o sheet.pdf --data names.csv --sheet a4 --rows 7 --cols 3 --start 4
labely print   badge.labely -p ble:<id> --var "name=Ada Lovelace"
labely watch   inbox/ --template badge.labely -p ble:<id>   # print files dropped in inbox/
labely check   label.labely                      # report printing problems
labely share   label.labely --qr label-qr.png    # print a labely:// link, write its QR code
labely open-link 'labely://open#v1.…' -o label.labely   # save a shared label
labely models                                    # every known printer model
labely run     label.labely --cmd <command> --params '{…}' --save
labely commands                                  # every command with its JSON schema
```

Printer addresses are `ble:<id>`, `usb:<port>`, `tcp:<host>[:<port>]`, `sim:<model>` (simulator)
or `fake:<dir>` (writes PNGs). Add `?model=<id>` for printers that are not NIIMBOT.
`labely print --help` lists the print options, and `--data -` reads CSV from standard input.
`labely export --sheet a4|letter|custom` puts the labels of a PDF multi-up on sheets, each at
its true size: `--rows`, `--columns`, `--margin-top`, `--margin-left`, `--gap-x`, `--gap-y`
(mm) and `--start` for a partly used sheet (`labely export --help`).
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
