# MCP tools and commands

## Tools

| Tool | Runs | Notes |
|---|---|---|
| `command_list` | `command.list {prefix?}` | Every command with its JSON Schemas. Start here. |
| `command_run` | `{id, params}` | Runs any command. |
| `command_batch` | `command.batch` | Several steps, atomic by default, with `$N` references. |
| `document_new` | `doc.new` | |
| `document_open` | `doc.open {path, dpi?}` | The path must be in an [allowed folder](usage.md#files). A NiimBlue JSON export (ADR-0043) or a ZPL label (ADR-0044) is imported. |
| `document_save` | `doc.save {path?}` | The path must be in an [allowed folder](usage.md#files). |
| `document_get` | `doc.get` | The full document JSON. |
| `render_preview` | `render.preview` | Returns a PNG `image` block. `png_base64` is removed from the JSON. |
| `check` | `doc.check` | |
| `device_list` | `device.list` | Connected printers. |
| `device_status` | `device.status` | Battery, lid, paper (RFID). |
| `print` | `print.submit` | Returns `forbidden` until the user allows printing. |
| `undo`, `redo` | `history.undo`, `history.redo` | |

The studio also serves `POST /print` beside `/mcp`: the `print.submit` params plus `template`
and `data` in one JSON body, for callers without an MCP client
([../automation.md](../automation.md), ADR-0051).

Hints:
- `readOnlyHint` is set for queries and for device tools that only read. A query writes nothing
  on disk: `doc.save` and `export.*` are edits that push no undo step.
- `destructiveHint` is set for device tools that do more than read, and for tools that write a
  file (`document_save`), since they can overwrite one.
- `openWorldHint` is set for device tools.

## Commands (API version 3)

| Id | Kind | Params |
|---|---|---|
| `command.list` | query | prefix |
| `command.batch` | edit | steps, atomic, stop_on_error, label, terse |
| `doc.new` | edit | width_mm, height_mm, name, corner_radius_mm, media, printer_model, density |
| `doc.open` | edit | path, dpi (NiimBlue and ZPL import) |
| `doc.save` | edit | path, doc_id |
| `doc.close` | edit | doc_id |
| `doc.share_link` | query | doc_id, qr_png (default false) → url (`labely://open#v1.…`, absent over link_limit), bytes, fits_link, fits_qr, link_limit (16384), qr_limit (1370), qr_png_base64 (ADR-0057) |
| `doc.open_link` | edit | url (a share link) → doc_id, name; a new unsaved document, checked like a `.labely` file (not undoable) |
| `doc.list` | query | → docs (doc_id, name, path, dirty, active) in open order |
| `doc.activate` | edit | doc_id (not undoable) |
| `doc.get` | query | doc_id |
| `doc.set_label` | edit | name, width_mm, height_mm, corner_radius_mm, media, printer_model, density, fit_length (continuous media: the length follows the content), fit_min_mm, fit_max_mm, fit_margin_mm, tail_length_mm (cable-label tail, 0 removes it), tail_side (`top`, `bottom`, `left`, `right`; default bottom) |
| `doc.rotate_label` | edit | direction (cw/ccw), rotate_content (default true); a tail turns with the label |
| `doc.check` | query | dpi, margin_mm, address, doc_id |
| `paper.list` | query | query (id, name, `50x30`, barcode), model, media, custom → papers [{id, name, width_mm, height_mm, corner_radius_mm, media, custom, barcodes}] |
| `paper.apply` | edit | id → label; a tail that no longer fits is removed with a warning |
| `paper.add` | edit | name, width_mm, height_mm, corner_radius_mm, media, barcode → paper with its `my:` id |
| `paper.delete` | edit | id (`my:` only) → unlinked |
| `paper.link`, `paper.unlink` | edit | barcode, id → previous |
| `template.list` | query | query, folder, category (`kitchen`, `office`, `cables`, `shipping`, `events`; starters only), paper (a paper id: sets `fits`, fitting first), fitting_only → library, folders, templates [{ref, name, folder, starter, category, width_mm, height_mm, paper, fits, printer_model}] |
| `template.new` | edit | ref (`starter:<id>` or `my:[<folder>/]<name>`), name |
| `template.save` | edit | name, folder, overwrite, doc_id → ref |
| `template.move` | edit | ref, name, folder → ref |
| `template.duplicate` | edit | ref (a starter or library template), name, folder → ref |
| `template.delete` | edit | ref (library only) |
| `template.folder` | edit | op (create, rename, delete), folder, to, with_templates → folders |
| `export.png` | edit | path, dpi, page, record, variables (values for this export only) |
| `export.pdf` | edit | path, dpi, records or count, variables (values for this export only), sheet (multi-up: page, page_width_mm, page_height_mm, rows, columns, margin_top_mm, margin_left_mm, gap_x_mm, gap_y_mm, start) → pages (one per label, or the sheets), labels, sheet (the layout used) |
| `element.add_text` | edit | frame\*, text, font_family, font_size_pt, bold, italic, underline, align, valign, line_spacing, letter_spacing_mm, wrap, fit (none, shrink, fill), invert, direction (horizontal, vertical), max_length_mm |
| `element.add_barcode` | edit | frame\*, data, symbology, human_readable, text_size_pt |
| `element.add_code2d` | edit | frame\*, data, symbology, ecc |
| `element.add_image` | edit | frame\*, path or data_base64, mime, fit, dither, threshold, brightness, contrast, invert |
| `element.add_pdf_page` | edit | path or data_base64 (PDF), page (1-based, default 1), crop {left, top, right, bottom}, x_mm, y_mm, width_mm, height_mm (all optional), rotation_deg, name, dpi, fit, dither (default threshold), threshold, brightness, contrast, invert → id, pages, page, x_mm, y_mm, width_mm, height_mm, width_px, height_px, dpi |
| `element.add_rect` | edit | frame\*, stroke_mm, fill, corner_radius_mm |
| `element.add_ellipse` | edit | frame\*, stroke_mm, fill |
| `element.add_line` | edit | frame\*, stroke_mm, dash_mm |
| `element.add_table` | edit | frame\*, row_count, column_count or cells (row-major texts), stroke_mm, font_size_pt, font_family, align |
| `element.table_edit` | edit | id, edit: {op: insert_row, delete_row, insert_column, delete_column, set_cell, merge, split, resize_row, resize_column, clear} |
| `element.add_icon` | edit | frame\*, icon (from icon.list), keep_aspect, invert |
| `element.add_border` | edit | frame\*, style (single, double, thick_thin, dashed, dotted, corners, ticket, scallop), stroke_mm, corner_radius_mm |
| `icon.list` | query | category |
| `font.list` | query | → fonts (family names for font_family) |
| `font.add` | ui | path (TTF/OTF/TTC) → added, fonts; loads the file for this session |
| `code.decode` | query | path or data_base64 → codes [{kind, symbology, text}] |
| `gs1.parse` | query | data (bracketed `(01)…` or raw with GS) → ok, data (bracketed), fields [{ai, value, title}], problems [{ai, kind, expected, message}] |
| `gs1.build` | query | fields [{ai, value}] → ok, data, fields, problems (as `gs1.parse`) |
| `qr.parse` | query | data → content {kind, …fields}, exact, ok, problems [{field, kind, message}] |
| `qr.build` | query | kind (text, url, wifi, contact, email, phone, sms) and its fields → data (escaped), ok, problems |
| `pdf.page` | query | path or data_base64 (PDF, ≤ 32 MiB), page (1-based, default 1), crop {left, top, right, bottom} (fractions of the page), max_px (preview side, default 1024, ≤ 2048, 0 = none) → pages, page, page_width_mm, page_height_mm, width_mm, height_mm, png_base64, width_px, height_px |
| `element.set_props` | edit | id, props (any frame or kind property, plus hide_when_empty (leave the element out of a label on which all its bindings are empty), flip_h, flip_v, color `black`/`red` (red prints red on models with `red`); text `spans` [{start, end, bold, italic, underline, font_size_pt}]; image `crop` {left, top, right, bottom} in 0–1; `mirror: null` unlinks a mirror copy). Every command that sets them limits font sizes to 1000 pt, line_spacing to 100, letter_spacing_mm to ±100 and strokes, dashes and corner radii to 10 000 mm |
| `element.move` / `.resize` / `.rotate` | edit | id, x_mm, y_mm / width_mm, height_mm / rotation_deg |
| `element.delete` | edit | ids |
| `element.duplicate` | edit | id, dx_mm, dy_mm |
| `element.mirror` | edit | id, axis (horizontal = left–right, vertical = top–bottom) → id of a linked copy that follows the source |
| `element.paste` | edit | elements (as in doc.get), assets, dx_mm, dy_mm → ids |
| `element.reorder` | edit | id, to (front, back, forward, backward) |
| `element.align` | edit | ids, edge (left, center, right, top, middle, bottom), to (selection, label; default selection for 2+ ids) → moved |
| `element.distribute` | edit | ids (3+), axis (horizontal, vertical) → moved |
| `element.group` | edit | ids (2+; members bring their whole group) → group, members |
| `element.ungroup` | edit | ids → ungrouped |
| `element.lock` | edit | ids, locked (default true) |
| `history.undo`, `history.redo` | edit | doc_id |
| `history.journal` | query | since |
| `selection.set` | ui | ids, mode (replace, add, remove, toggle) |
| `selection.get` | query | doc_id |
| `variable.set` | edit | name, value (used as `{{name}}`), ask_at_print (the print forms ask for it), prompt (label of that field) → name, value, previous, ask_at_print, prompt |
| `data.attach_csv` | edit | path or text, delimiter, header |
| `data.attach_xlsx` | edit | path (.xlsx, .xls, .ods), sheet, header |
| `data.attach_vcard` | edit | path (.vcf) or text (vCard 2.1, 3.0, 4.0) → columns name, organisation, street, postcode, city, region, country, phone, email; one record per card, the preferred (else first) address, phone and e-mail; unreadable cards skipped with a warning |
| `data.attach_images` | edit | paths (1–500), column (default `image`), place, fit, dither → one record per image, element_id |
| `data.detach` | edit | doc_id |
| `data.get` | query | from (1-based), limit |
| `data.bind` | edit | id, column (a column, serial or variable) |
| `data.preview_record` | query | record (1-based) |
| `data.find_record` | query | value (trimmed, exact), column (default: any) → first record (1-based), matches |
| `data.set_serial` | edit | name (default `serial`), start (a number, or text in the kind: `"AA"`, `"FF"`), step, digits, prefix, suffix, kind (`decimal`, `hex_upper`, `hex_lower`, `alpha_upper`, `alpha_lower`), restart (`job`, `record`) |
| `data.remove_serial` | edit | name |
| `render.preview` | query | dpi, page, record, variables (values for this preview only), fit_length (false: a fitted label at the length of its design) |
| `device.scan` | device | timeout_ms |
| `device.list` | device | |
| `device.models` | device | |
| `device.connect`, `.disconnect`, `.status` | device | address |
| `paper.detect` | device | address, doc_id → rfid, barcode, media, remaining, paper, matches_label |
| `device.calibrate` | device | address, media (default: the label's) |
| `device.settings` | device | address → settings {auto_off_level, sound_power, sound_bluetooth} |
| `device.set_settings` | device | address, auto_off_level (1–4), sound_power, sound_bluetooth → settings |
| `print.submit` | device | address, copies, density, records, count, copies_column, variables (`{name: value}` for this job only, the document is not changed), offset_x_mm, offset_y_mm, mirror, rotate_180, grayscale (models with `gray`), cut (`none`, or a mode from the model's `cut`: `partial`, `full`, `half`), wait; red elements go out as a red plane → job_id, state |
| `job.list` | query | → paused, jobs [{id, state, address, doc_name, pages_done, pages_total, error, …}] |
| `job.get` | query | id |
| `job.wait` | device | id, timeout_ms (default 60000, max 600000) |
| `job.cancel` | device | id |
| `job.pause`, `job.resume` | device | → paused |
| `job.clear` | device | → removed (finished jobs only) |
| `job.history` | query | limit, offset → total, entries [{id, printed_at, doc_name, pages_printed, state, file}] |
| `job.history_open` | edit | id → doc_id, name |
| `job.history_delete` | edit | ids |
| `job.history_clear` | edit | |

\* `frame` is `x_mm, y_mm, width_mm, height_mm`, plus optional `rotation_deg` and `name`. Every
document command also takes an optional `doc_id`; the default is the active document. The JSON
Schemas from `command_list` are the authority.

### Atomic batches

`command.batch` is atomic by default: a failing step restores the session, so it refuses every
step that a rollback cannot take back, with `bad_params` on `steps.N.id` before any step runs:

- device commands (kind `device`) that do more than read: `print.*`, `device.scan`,
  `.connect`, `.disconnect`, `.calibrate`, `.set_settings`, and `job.wait`, `.cancel`,
  `.pause`, `.resume`, `.clear`;
- file writes: `doc.save`, `export.*`;
- library writes: `template.save`, `.move`, `.duplicate`, `.delete`, `.folder`; `paper.add`,
  `.delete`, `.link`, `.unlink`; `job.history_delete`, `job.history_clear`;
- `doc.open`, `doc.open_link`, `doc.close`, `history.*` and a nested `command.batch`.

Run these on their own after the batch, or pass `atomic: false`, where every successful step
stays. `font.add` is allowed; a font it loaded stays loaded when the batch fails.

Device commands that only read run in an atomic batch, so a later step can use their result
through a `$N` reference: `device.list`, `device.models`, `device.status`, `device.settings`
and `paper.detect`. The last three ask the printer and fail with `device_unavailable` when it
does not answer, which rolls the batch back like any other failing step. Their MCP tools
(`device_list`, `device_status`) are annotated read-only, not destructive.

### Batches that wait for a printer

The user can go on editing while a step waits for a printer or the print queue:

- **Atomic** (`device.status`, `device.settings`, `paper.detect`): the edits appear at the end,
  all at once. If a document the batch touches was edited or closed meanwhile, or both sides
  opened a document, the batch fails with `cancelled` and nothing was changed. Such a batch
  only reads from the printer, so it is safe to read the document again and repeat it.
- **`atomic: false`** (also `print.submit`, `job.wait`, `device.connect`, …, or a nested batch):
  each step runs like a call of its own, so the user's edits can fall between two steps and
  both stay. Give `doc_id` in the steps, because the user may switch documents. `results` says
  what ran: never repeat the whole batch after a failed step, or it prints again.

Template library writes (`template.save`, `.move`, `.duplicate`, `.delete`, `.folder`) are not
journaled and cannot be undone. They address templates by reference inside the library
directory, so they are not limited by the file roots; `export.*` paths are.

Print jobs go through a queue with one worker. `print.submit` waits for its job by default;
with `wait: false` it returns `{job_id, state: "queued"}` at once. The parameters and the
first label are checked at submit (`bad_params`); the other labels are rendered while the job
prints, so one of them that cannot be rendered fails the job with `device_error` ("cannot
render page …") after the labels before it have printed. A paused queue finishes the
running job and starts no new one; a waited `print.submit` on a paused queue fails with
`bad_params`. `job.cancel` drops a queued job or stops the running one at the next label
(state `cancelled`, error code `cancelled`); it is served while another call's waited
`print.submit` or `job.wait` is still running, and so are edits. `job.*` commands are not gated by "Allow agents to print". The print
history (`job.history*`) keeps every job that reached a printer, with a snapshot of the
document; it is not limited by the file roots, and its writes cannot be undone.

Label paper: `std:` papers are Labely's bundled sizes, `my:` papers are the user's. The printer
reads a barcode from the roll's RFID tag; `paper.link` remembers which paper that barcode is,
so `paper.detect` and the `paper_mismatch` check recognise the roll next time. To use the
loaded paper: `paper.detect`, then `paper.apply {id}` when `matches_label` is false; for an
unknown barcode, `paper.link {barcode, id}` (or `paper.add {…, barcode}`) first. Paper library
writes are not undoable or journaled and are not limited by the file roots.
`device.calibrate` feeds labels, so like `print.*` it needs "Allow agents to print".
Settings a printer does not report are left out of `device.settings`.

Printer addresses:
- `ble:<id>`
- `usb:<port>`
- `tcp:<host>[:<port>]`: a network printer, port 9100 by default. An IPv6 address goes in
  brackets when a port follows it: `tcp:[fe80::1]:9100`.
- `ble:`, `usb:` and `tcp:` take `?model=<id>` for a printer that is not a NIIMBOT and cannot
  say what it is, for example `tcp:192.168.1.50?model=generic.zpl_203`. `device.models` lists
  the ids.
- `sim:<model id>`: the protocol simulator.
- `fake:<dir>[?model=<id>&delay_ms=<n>]`: writes PNGs to `<dir>/job-NNNN/`; `delay_ms` makes
  each page take that long, to watch the queue.

While agent printing is off, `device.connect` accepts `ble:`, `sim:`, the `usb:` ports that
`device.scan` lists, `fake:` directories below the file roots, and any address the user has
already connected. Every other address returns `forbidden`.

## Bindings

`{{name}}` in a text, barcode or 2D-code string is filled at render and print time. It resolves
to a data column, then a serial, then a variable. A variable set with
`variable.set {ask_at_print: true}` is asked for in the print dialogs of the studio and the
mobile apps (ADR-0048), and on their operator screen for a label opened for printing
(ADR-0058). Its value there, and any `variables: {name: value}` given to
`print.submit`, `export.png`, `export.pdf` or `render.preview`, is used for that job only: the
document, its undo history and its file stay as they are. Date bindings are computed at render time:

| Binding | Example output |
|---|---|
| `{{now}}` | `2026-11-14` |
| `{{now:%d.%m.%Y %H:%M}}` | `14.11.2026 09:30` (chrono strftime) |
| `{{now+30d}}`, `{{now-2h:%H:%M}}`, `{{now+1M:%Y-%m}}` | offset units: s, m (minutes), h, d, w, M (months), y |

An image element whose `asset` is a binding, e.g. `{{image}}`, shows the asset whose key the
binding yields. `data.attach_images` fills such a column with one asset key per record.

The clock is the local time unless the `now` variable is set (`YYYY-MM-DD[ HH:MM[:SS]]`), which
pins it. Pin it for reproducible previews and tests.

### Binding modifiers

A binding is `{{name[:format][|modifier]…}}` (ADR-0049). The set is fixed and small; there are
no expressions or conditions.

| Written | Effect | Example (value → output) |
|---|---|---|
| `{{qty:05}}` | Number format: pad with zeros to 5 characters. | `42` → `00042` |
| `{{price:.2}}`, `{{price:08.2}}` | Number format: round to 2 decimals (half away from zero); with padding. | `3.14159` → `3.14`, `00003.14` |
| `{{phone\|default=n/a}}` | Text used when the value is empty. | (empty) → `n/a` |
| `{{name\|upper}}`, `{{name\|lower}}` | Letter case. | `Ada` → `ADA`, `ada` |
| `{{line2\|skipline}}` | Drop the line of the text the binding stands in when the value is empty. | `A\n{{line2\|skipline}}\nB` → `A\nB` |

- Empty means nothing but white space. Modifiers combine in any order
  (`{{qty:03|default=0|upper}}`) and always apply as default, then format, then case; each can
  be given once.
- A number format changes plain decimal numbers (`-12`, `3.50`) only; other text passes through.
- A line with several `skipline` bindings is dropped when all of them are empty. Text of the
  line outside bindings does not keep it, so `Tel: {{phone|skipline}}` goes as a whole.
- A date binding keeps `:` for its strftime format and takes the modifiers after it:
  `{{now:%b %Y|upper}}`.
- A name that exists as written wins: with a column called `Price: EUR`, `{{Price: EUR}}` is
  that column. Such a name cannot take modifiers.
- An unknown name stays on the label as written, also with modifiers, and so does a binding
  whose modifiers do not parse. `doc.check` reports the second as `binding_invalid`.

`element.set_props {props: {hide_when_empty: true}}` leaves a text, barcode, 2D code, image or
table out of every label on which all its bindings are empty (after `default`). Use it for a
caption such as `Tel: {{phone}}` or for a barcode of an optional column. An element without
bindings is never hidden by it.

## Length fitted to the content

On `continuous` media `doc.set_label {fit_length: true}` makes every label as long as its
content (ADR-0050): it ends `fit_margin_mm` (default 2) after its last printed dot, and is
never shorter than `fit_min_mm` (default 10) or longer than `fit_max_mm` (default 300).
`fit_length: false` switches it off. On other media it is refused, and a file that has it is
printed at its fixed length.

- The length is measured per label on the print raster, so data records, serials, job
  `variables`, `hide_when_empty` and `skipline` change it. `render.preview {record}` and
  `export.png` return the fitted raster (see `height_dots`), `export.pdf` sizes each page to
  its label, and `print.submit` feeds each label at its own length.
- `height_mm` stays the length of the design and is what the editors draw
  (`render.preview {fit_length: false}`). Elements may lie past it, up to `fit_max_mm`.
- Text is drawn inside its box. For a line of text along the tape, turn the box
  (`rotation_deg: 90`), make it as long as the longest text and leave the text start-aligned:
  the label ends after the text.
- A frame or a filled shape counts as content for its whole height.
- `doc.check` reports `length_cut` when the first label needs more than `fit_max_mm`.
- Not tried on a continuous-roll printer yet; it runs on the simulators.

## Cable labels with a tail

`doc.set_label {tail_length_mm, tail_side}` gives a cable label a tail (ADR-0054): a blank
strip at one edge of the label that wraps around the cable.

```json
{"id": "doc.set_label", "params": {"width_mm": 12, "height_mm": 60, "tail_length_mm": 20, "tail_side": "bottom"}}
```

- The tail is part of the label: `width_mm` × `height_mm` is the whole piece of media, and
  the content goes in the rest (here 12 × 40 mm at the top). `top` and `bottom` take the tail
  from the height (the feed), `left` and `right` from the width.
- `tail_length_mm` must be above 0 and shorter than the side it is taken from; 0 removes the
  tail. `tail_side` alone moves an existing tail; a new tail defaults to `bottom`.
- Nothing is masked: the renderer prints what is there, as for an element past the label
  edge. `doc.check` reports each element that reaches into the tail as `in_tail`. Editors
  shade the tail; previews and exports show the printed result, so the tail is blank there.
- `doc.rotate_label` turns the tail with the label. `paper.apply` keeps it when it still fits.
- A tail and `fit_length` exclude each other (`bad_params`). On a PDF sheet the tail is
  part of the cell, like the rest of the label.

## Labels on a sheet (`export.pdf {sheet}`)

`export.pdf` writes one page per label. With `sheet` it lays the labels out multi-up on A4,
Letter or custom pages, for sticker sheets in an office printer (ADR-0052):

```json
{"path": "labels.pdf", "sheet": {"page": "a4", "rows": 7, "columns": 3,
  "margin_top_mm": 15.15, "margin_left_mm": 7.25, "gap_x_mm": 2.5, "gap_y_mm": 0, "start": 4}}
```

- `page` is `a4` (default), `letter` or `custom` with `page_width_mm` and `page_height_mm`.
- A cell is the size of the label: labels are never scaled. Make the document as large as one
  sticker (`doc.set_label`). `gap_x_mm` and `gap_y_mm` are the space between two cells.
- `rows` and `columns` default to as many as fit; a margin left out centres the grid.
  `sheet: {}` fills and centres an A4 page.
- Cells fill row by row from the top left. `start` (1-based) is the first cell used on the
  first sheet, for a partly used sheet; further sheets start at cell 1.
- A grid that does not fit the page is `bad_params` (`param`: `sheet.columns` or
  `sheet.rows`), never clipped.
- `records`, `count` and `variables` work as without a sheet. A `fit_length` label has its
  design length on a sheet (a warning says so).
- The result has `pages` (sheets), `labels` and `sheet`, the layout with the defaults filled in.

## Symbologies and GS1 data

`element.add_barcode` `symbology`: `code128` (default), `code128_a`, `code128_b`, `code128_c`,
`gs1_128`, `code39`, `code93`, `ean13`, `ean8`, `upc_a`, `upc_e`, `itf`, `itf14`, `codabar`,
`msi`, `msi_1010`, `msi_plain`. `element.add_code2d` `symbology`: `qr` (default), `data_matrix`,
`pdf417`, `aztec`, `gs1_data_matrix`, `gs1_qr` (ADR-0056).

- `ean13`, `ean8`, `upc_a`, `upc_e` and `itf14` add the check digit when the data leaves it out.
  `itf14` takes 13 or 14 digits and is drawn inside a bearer-bar frame.
- `msi` adds one mod-10 check digit, `msi_1010` two, `msi_plain` none. MSI takes digits only.
  MSI cannot be decoded back, so `doc.check` does not report it as `code_unreadable`.
- `gs1_128`, `gs1_data_matrix` and `gs1_qr` take GS1 data: AIs in brackets,
  `(01)09501101530003(17)250101(10)LOT7`, or a raw element string with ASCII GS (0x1D) after
  variable-length values. Write a bracket inside a value as `\(` or `\)`. The encoder adds the
  FNC1 in first position and the separators.
- The AI table checks length, digits, the GS1 character set, the GTIN/SSCC/GLN/GSIN/GRAI check
  digit and `YYMMDD` dates (day `00` allowed) of 00, 01, 02, 10–17, 20–22, 30, 37, 240, 241,
  250, 251, 310n–316n, 320n, 330n–337n, 340n, 390n–393n (n = decimal places), 400–403,
  410–417, 420–422, 8003, 8004, 8008, 8020 and 90–99. Any other AI encodes with a warning.
- Check before setting the data: `gs1.parse {data}` or `gs1.build {fields}`; then
  `element.set_props {id, props: {data}}`. `doc.check` reports problems as `gs1_data`.

## Wi-Fi, contact and link codes (`qr.build`, `qr.parse`)

A QR, Data Matrix or Aztec code holds a standard string for its content type (ADR-0060).
`qr.build` writes it with the escaping done; set the result with `element.set_props`.

| kind | fields | data |
|---|---|---|
| `wifi` | ssid, password, security (`wpa` default, also WPA2/WPA3; `wep`; `nopass`), hidden | `WIFI:T:WPA;S:Home\;1;P:secret;;` |
| `contact` | name, organisation, phone, email, address | vCard 3.0 |
| `email` | email, subject, message | `mailto:a@b.co?subject=Hi%20there` |
| `phone` | phone | `tel:+3612345678` |
| `sms` | phone, message | `SMSTO:+3612345678:Hello` |
| `url` | url (`https://` added without a scheme) | `https://example.com` |
| `text` | text | as is |

- `qr.parse {data}` reads data back into `content`; data of no known form is `text`. `exact` is
  false when rebuilding would drop parts (`T:SAE`, MECARD, extra vCard properties): change
  the data only when a field really changes.
- `problems`: `empty`, `email`, `phone` are errors; `ssid_length`, `password_length` warnings.
  Values with `{{bindings}}` are neither escaped nor checked.

## A PDF page as an image (`pdf.page`, `element.add_pdf_page`)

A PDF page, or a part of it, is placed as an image element (ADR-0053): a shipping label cut
out of an A4 page. Look at the page first, then import the part:

```json
{"id": "pdf.page", "params": {"path": "parcel.pdf", "page": 1, "max_px": 800}}
{"id": "element.add_pdf_page", "params": {"path": "parcel.pdf", "page": 1,
  "crop": {"left": 0.02, "top": 0.02, "right": 0.5, "bottom": 0.52}}}
```

- **Crop.** `left`, `top`, `right` and `bottom` are fractions 0–1 of the page as a viewer
  shows it (after its rotation), from the top-left corner, with `left < right` and
  `top < bottom`. `pdf.page` returns the page size in mm and a gray PNG of the page (or of a
  `crop`, to check it), so `10 mm from the left of a 210 mm page` is `10 / 210`.
- **Frame.** Without `width_mm` and `height_mm` the part is placed at its true size, shrunk to
  fit the label, and centred. With one of them the other follows the aspect ratio.
- **Sharpness.** The part is rasterised for its frame at `dpi` (default: the label's printer
  model, else 203), one pixel per printer dot, and converted with `dither: "threshold"`. Use a
  dithering mode for a page that is a photo.
- **Limits and errors.** 32 MiB per file, 8192 px a side and 16 million px per raster; a
  file whose streams decode to more than 128 MiB each or 512 MiB in all, or with an image
  over 50 million px, is refused as too large. A
  password-protected, damaged or oversized file and a page that does not exist give
  `bad_params` with `param` and a `hint`. A build without the `pdf` feature answers
  `disabled`.
- The result is an ordinary image element: `element.set_props` changes its dither, threshold
  or crop afterwards, and one `history.undo` removes it.

## `doc.check` rules

| Rule | Severity | Meaning |
|---|---|---|
| `out_of_bounds` | warning | The element extends outside the label. With `fit_length`, the label's end is `fit_max_mm`. |
| `in_margin` | warning | The element is inside `margin_mm` of the edge. Checked only when `margin_mm` is given. |
| `outside_printable` | warning | The element is outside the model's printable head width. |
| `label_too_wide` | error | The label is wider than the model's print width. |
| `dpi_mismatch` | warning | The check dpi differs from the model's dpi. |
| `density_out_of_range` | error | The density is outside the model's range. |
| `paper_mismatch` | warning | The printer's RFID paper differs from the label: size and media when its barcode is linked to a paper, else media only. The hint names the `paper.apply` id. |
| `binding_invalid` | error | A date binding has a bad offset or format, e.g. `{{now+3q}}`, or a binding of a known name has an unknown modifier or a bad number format, e.g. `{{qty\|title}}`, `{{qty:abc}}`. |
| `binding_missing` | warning | A `{{name}}` matches no data column, serial or variable. |
| `binding_empty` | info | A bound variable is empty, or a bound column is empty in some records. Not reported when the binding has `default` or `skipline`, or the element has `hide_when_empty`. |
| `data_empty` | warning | The attached data source has no records. |
| `nothing_drawn` | warning | A visible rect or ellipse has `stroke_mm: 0` and `fill: false`, so it prints nothing. |
| `render_failed` | error | The page could not be rendered. |
| `text_overflow` | error | The text does not fit its box. |
| `text_shrunk` | info, or warning below 5 pt | The text was auto-shrunk. |
| `encode_failed` | error | The data is invalid for the symbology, or the box is too narrow or too low for the code. The issue's `detail` field has the encoder's reason on its own. |
| `module_too_narrow` | warning | The narrowest bar or module is under 2 dots. |
| `quiet_zone` | warning | There is not enough blank space around the code: 10 modules for 1D, 4 for QR. With `fit_length`, the label's end is its fitted length. |
| `code_unreadable` | warning | The code does not decode back from the rendered raster. |
| `bad_asset` | error | The image is missing or undecodable, the icon is unknown, the table is inconsistent, or the element's box is too large to draw. |
| `font_fallback` | info | The requested font is unavailable. |
| `low_contrast` | warning | The dithered image is under 2 % or over 98 % black. |
| `length_cut` | warning | A label with `fit_length` needs more than `fit_max_mm` for its first record: it is cut off there. |
| `in_tail` | warning | The element's box reaches into the tail of a cable label (one issue per element). |
| `gs1_data` | error, or warning for an AI outside the table | An AI value of a `gs1_128`, `gs1_data_matrix` or `gs1_qr` code breaks the AI table. `detail` names the AI and the rule, e.g. `AI (01) check digit should be 3, not 4`. Such a code is not encoded, and no `encode_failed` is reported for it. |

Paper size is not compared yet, because that needs the label paper database (Phase 3).
