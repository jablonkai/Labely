# ADR-0050: Length fitted to the content on continuous media

- Status: proposed
- Date: 2026-12-14

## Context
A label on a continuous roll had the fixed length of the document (issue #214): `height_mm`
of `LabelSpec`. `Paper::fits` only skipped the length match for continuous paper. A short
label wasted tape, and a label with more content than the document was long was cut, until
the user resized the document by hand. In a merge every record got the same length. gLabels'
most-reacted request is an automatic length for tape, and Brother P-touch Editor fits the
length unless "Fix Length" is ticked.

`height_mm` is the feed axis of every document: `doc.rotate_label` swaps width and height, and
the drivers never turn a page (`prepare_for_head`, protocol.md §7.1), whatever the model's
`print_direction`. So the length to fit is always the height, for upright and turned designs
alike, and no other case has to be rejected.

Rejected: the union of the element boxes as the extent. A text box keeps its size when
`skipline` drops a line or the text is short, so a turned line of text, the usual tape label,
would never get shorter. Rejected: fitting inside `labely-render`. The fake renderer of
`labely-testkit` and any later renderer would need the same code, and the editors' canvases
would lose the design length. Rejected: a new `Renderer` method that measures. The print
raster already says where the last dot is.

## Decision
- **A field on the label.** `LabelSpec.fit_length` is an optional
  `FitLength {min_mm, max_mm, margin_mm}` (`crates/core/src/document.rs`). It is left out of
  the file when unset, so a document without it is saved byte for byte as before, and
  `FORMAT_VERSION` stays 2. It counts only while `media` is `continuous`
  (`LabelSpec::active_fit`); on other media it is kept and ignored.
- **`doc.set_label` sets it.** `fit_length` (bool) switches it on or off; `fit_min_mm`,
  `fit_max_mm` and `fit_margin_mm` change one length each and default to 10, 300 and 2 mm.
  Switching it on for another media is `bad_params`, as is a length without the fit, a
  minimum above the maximum and a negative margin. No command was added.
- **Measured on the raster.** `labely_core::fit::render_label` (`crates/core/src/fit.rs`)
  renders the label once, on a canvas as long as the lowest element box reaches plus 5 mm
  (never longer than `max_mm`), finds the last row with a black dot
  (`Bitmap1::last_black_row`) and cuts or extends the raster, its red plane and its gray
  stage to `content + margin`, clamped to `min_mm`..`max_mm` in whole dots
  (`Bitmap1::with_height`). Elements have absolute positions, so the result is the start of
  the label at a fixed length, dot for dot. A blank label gets `min_mm`. Without an active fit
  the call is the renderer's own `render`: one render, the same raster as before.
- **Per label.** The measurement uses the label's binding values, so data records, serials,
  job variables (ADR-0048), `hide_when_empty` and `skipline` (ADR-0049) all change the length.
  Each page of a document is fitted on its own.
- **Where it is used.** `render.preview` and `export.png` return the fitted raster
  (`height_dots`); `render.preview {fit_length: false}` returns the design at `height_mm`. `export.pdf` gives each page its own height (`pdf::write_pdf_lengths`).
  `print.submit` renders every page of the job through it (`JobPages::render`), and a positive
  `offset_y_mm` adds its rows after the margin so the moved print keeps it; mirror and the
  180° turn work on the fitted page. `doc.check` renders through it, takes `max_mm` as the
  label's end for `out_of_bounds` and `in_margin`, and reports `length_cut` (warning) when the
  first label needs more than `max_mm`.
- **Drivers.** Nothing changed in `crates/protocol`, `crates/printers/src` or
  `crates/transport`. A driver gets each page as a `Bitmap1` and already sent as many rows as
  the page has: ESC/POS, Phomemo and Marklife as raster rows, TSPL in `SIZE` and `BITMAP`,
  ZPL in `^LL` and `^GF`, NIIMBOT in its page size. Pages of different lengths in one job
  needed no new protocol fact (ADR-0001). Two tests pin it: one in
  `crates/printers/tests/it.rs` for every stream model with continuous media, one in
  `crates/ffi/tests/it.rs` from `print.submit` to the NIIMBOT simulator.
- **Editors keep the design length.** The canvases of the studio and the mobile shells draw
  `height_mm`. The studio's preview window and print dialog show the fitted raster of the
  current record (`canvas::ensure_raster`). On Android and iOS `EditorState.preview` is the
  design (`render.preview {fit_length: false}`, or the FFI `render_png`) and
  `EditorState.printed` the fitted raster, which the print sheets show at its own length.
  No FFI method changed (ADR-0042).
- **Frontends.** The switch and the three lengths are in the label settings while the paper
  type is continuous: the studio's label tab (`inspector::label_tab`), Android's
  `LabelSettingsSheet` and iOS's `LabelSettingsSheet`. CLI and MCP reach it through
  `doc.set_label`.

## Consequences
- The schemas of `doc.set_label`, `render.preview` and of the document changed. `API_VERSION` stays 3: there is
  no release tag yet, and the hash pinned in `crates/core/tests/it/schema.rs` is updated.
- A Labely from before this change refuses a file that has `fit_length` with a parse error for
  an unknown field.
- **Not run on hardware.** No continuous-roll printer has been here; everything ran on the
  simulators and fakes. *Unverified:* whether each printer feeds exactly the rows it gets on
  continuous media, the least length a model accepts, and how a cutter behaves with labels
  of mixed length. `ModelInfo` has no maximum length, so `fit_max_mm` is not checked against
  the model.
- The content is what prints black. A frame around the whole design, an inverted text box and
  a filled shape keep the label as long as they are. A text box must be as long as the
  longest text it may hold, since text is drawn inside its box: for a turned line of text,
  make the box long and let the fit cut the label after the text.
- Mirror copies (`element.mirror`) keep the place they have on the design; they are not
  placed again for the fitted length.
- `doc.check` measures the first record only. A later record that reaches `max_mm` is cut
  without a warning.
- A fitted label is rendered once, on its probe canvas, which is at most `max_mm` long: a job
  of long labels costs as much as the same labels at a fixed length. The mobile editors
  render a fitted document twice per change, for the canvas and for the print sheet.
- The mobile rows are not in `design/labely-mobile.figcraft`; they reuse the sheets' switch
  and length-field rows. *Unverified* on a phone.
