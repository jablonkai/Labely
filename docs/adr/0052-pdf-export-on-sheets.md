# ADR-0052: PDF export multi-up on sheets

- Status: proposed
- Date: 2026-12-14

## Context
`export.pdf` wrote one PDF page per label, sized to the label (ADR-0018). A label could not be
laid out on an A4 or Letter sticker sheet, so somebody with an office printer and no label
printer could not use Labely (issue #216). Label LIVE aligns labels with sheets, and gLabels
describes every sheet as a grid (`nx`, `ny`, `x0`, `y0`, `dx`, `dy`).

Rejected: a table of sheet products (Avery, Herma). It is a data set to maintain and a second
product; the grid is enough to describe any of them. Rejected: scaling a label into a cell, and
clipping a grid that is larger than the page. Both print labels that miss the stickers without
saying so. Rejected: storing the sheet in the document. No export option is stored today (dpi,
records and the path are asked every time), and a sheet belongs to the paper in the office
printer, not to the label. Rejected: cut marks and a calibration offset for the office printer.

## Decision
- **A job parameter.** `export.pdf` takes an optional `sheet` object
  (`crates/core/src/sheet.rs`, `SheetParams`): `page` (`a4` 210 × 297 mm, the default;
  `letter` 215.9 × 279.4 mm; `custom` with `page_width_mm` and `page_height_mm`, 10–2000 mm),
  `rows`, `columns` (1–100), `margin_top_mm`, `margin_left_mm`, `gap_x_mm`, `gap_y_mm`
  (default 0) and `start`. Nothing is stored in the document. Without `sheet` the code path
  and the file are the ones from before, byte for byte.
- **The grid.** A cell has the size of the label (`width_mm` × `height_mm` of the document):
  a label is placed at its true size and never scaled. Column `c` and row `r` (0-based) have
  their top left corner at `margin_left_mm + c × (width + gap_x_mm)` and
  `margin_top_mm + r × (height + gap_y_mm)` from the top left of the page. The gaps are the
  space between two cells, not the pitch.
- **Defaults.** `rows` and `columns` left out mean as many as fit: the largest `n` with
  `n × cell + (n − 1) × gap ≤ page − 2 × margin`, a given margin kept on both sides. A margin
  left out centres the grid on that axis. `sheet: {}` is an A4 page filled and centred.
- **A grid that does not fit is refused.** `margin + n × cell + (n − 1) × gap` may not pass
  the page (0.01 mm of slack for decimal sizes). The error is `bad_params` with `param`
  `sheet.columns` or `sheet.rows` and a message with the numbers; nothing is rendered or
  written. The same holds for a label larger than the page, a negative margin or gap, a
  `custom` page without its size and a size given for `a4` or `letter`. Only the left and top
  edge and the page size are checked: the unprintable border of an office printer is not known.
- **Fill order and start.** Cells are filled row by row from the top left. `start` (1-based,
  1 to `rows × columns`) is the first cell filled on the first sheet, for a sheet that is
  partly used; the following sheets start at their first cell
  (`SheetLayout::cell`, `SheetLayout::sheets`).
- **What is a label.** The job is planned as before: with data one label per record of
  `records`, without data `count` labels with the serials advancing, `variables` for the job
  (ADR-0048), at most 5000. Every page of a document is a cell of its own, in order.
  `export.pdf` has no `copies`, with or without a sheet.
- **Fitted lengths are not used.** The cells of a sheet have one size, so a label with
  `fit_length` (ADR-0050) is rendered at the length of the design (`Renderer::render`, not
  `fit::render_label`) and the result carries a warning. Not refused: the same document goes
  to a tape printer and to a sheet.
- **The PDF.** `pdf::write_pdf_sheets` writes one page per sheet with the MediaBox of the
  page in points (A4: `595.276 × 841.890`). Every label is its own 1-bit image XObject, the
  print raster at `dpi`, drawn with `q w 0 0 h x y cm /ImN Do Q`: the matrix gives the place
  and the size in points, the dots are not resampled, and `/Interpolate false` keeps them
  crisp. Equal labels are not shared between cells.
- **The result.** `pages` is the number of sheets, the new `labels` the number of rasters, and
  `sheet` the layout used with every default filled in (`SheetLayout`). Without `sheet`,
  `labels` equals `pages` and `sheet` is left out.
- **Frontends.** *CLI:* `labely export … --sheet a4|letter|custom` with `--page-width`,
  `--page-height`, `--rows`, `--columns` (`--cols`), `--margin-top`, `--margin-left`,
  `--gap-x`, `--gap-y` and `--start`, in mm; they need `--sheet` and a `.pdf` output.
  *Studio:* the export dialog shows "Sheet of labels" for PDF (`dialogs::SheetForm`), and
  below the fields what core makes of them for this label ("Per sheet: 3 × 7") or core's
  refusal. *Android and iOS:* the same switch and rows in `ExportSheet`
  (`SheetOptions.params` in `EditorLogic.kt` and in LabelyKit's `Export.swift`), sent through
  `export.pdf`; no FFI method changed (ADR-0042). 0 rows or columns is "Auto", and "Centre on
  the page" leaves the margins out. MCP reaches it through `command_run`.

## Consequences
- The schema of `export.pdf` changed (the `sheet` parameter, `labels` and `sheet` in the
  result). `API_VERSION` stays 3: there is no release tag yet, and the hash pinned in
  `crates/core/tests/it/schema.rs` is updated.
- **Not printed.** No sheet went through an office printer. The files were read back in the
  tests (page count, MediaBox, the rectangle of every label) and on iOS through CoreGraphics.
  *Unverified:* how well a printer holds the position. A viewer that prints with "fit to
  page" scales the sheet; it must print at 100 %.
- No sheet-product table, no cut marks, no calibration offset and no landscape switch
  (a `custom` page of 297 × 210 mm does it). A product table can sit on top of `sheet` later.
- The studio's sheet fields are in mm also when the units are inches; the phones use the
  length fields of the chosen unit.
- The studio does not remember the sheet between two exports, and the phones forget it when
  the sheet closes, like the other export options.
- The mobile rows are not in `design/labely-mobile.figcraft`; they reuse the sheets' switch,
  segmented, stepper and length-field rows. *Unverified* on a phone. The phones show a grid
  that does not fit as the engine's error after Export, not while typing.
- A red plane (two-colour labels) is not in the PDF, as before.
