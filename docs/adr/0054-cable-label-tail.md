# ADR-0054: Cable labels with a tail

- Status: proposed
- Date: 2026-12-14

## Context
Cable labels were starter templates only (`Cables` category in
`crates/core/src/commands/template.rs`). A wrap-around cable label is one piece of media: a
part that carries the text and a blank tail that wraps around the cable. The label had no tail,
so the editors could not show it, `doc.check` could not keep content out of it, and the
NiimBlue importer dropped `tailLength` with a warning (issue #218; the import is #227).

NiimBlue's label has `tailPos` (`right`, the default, `bottom`, `left`, `top`) and
`tailLength` in the units of `size` (MIT source, `src/types.ts`; `CustomCanvas.getLabelBounds`
in `src/fabric-object/custom_canvas.ts`). The tail is inside `size`: the bounds for content
shrink by `tailLength` on that side, and the canvas draws the tail gray outside them.

Rejected: a tail added to the label size. The stock is sold and measured as one piece, the
paper library and `paper.apply` compare the whole size, and NiimBlue counts it inside.
Rejected: masking the tail in the renderer. Labely never clips the print raster to the label
shape (corners, elements past the edge); `doc.check` reports such content instead. A mask would
need every render path (`fit`, `export.*`, `print.submit`, the FFI `render_png`, the studio
canvas) to agree. Rejected: tail sides relative to the feed. The design sides are what the
user sees and what NiimBlue stores; `doc.rotate_label` keeps them in step with the paper.

## Decision
- **A field on the label.** `LabelSpec.tail` is an optional `Tail {side, length_mm}`
  (`crates/core/src/document.rs`), `side` one of `top`, `bottom`, `left`, `right` as the label
  is drawn (`top` leaves the printer first; `left` and `right` are across the printhead). It is
  left out of the file when unset, so a document without it saves byte for byte as before;
  `FORMAT_VERSION` stays 2.
- **Inside the label.** `width_mm` × `height_mm` is the whole piece of media, tail included.
  `top`/`bottom` take `length_mm` from the height, `left`/`right` from the width.
  `LabelSpec::tail_rect` and `printable_rect` give the two areas. Example: 12 × 60 mm with
  `{side: bottom, length_mm: 20}` has a 12 × 40 mm area for content at the top.
- **Not masked.** The renderer prints what is there; a document with a tail renders the same
  raster as without. Previews, exports and prints show the printed result, so the tail is blank
  in them when the design keeps out of it. On a PDF sheet (ADR-0052) the tail is part of the
  cell, like the rest of the label.
- **`doc.set_label` sets it.** `tail_length_mm` (0 removes the tail) and `tail_side` (a new
  tail defaults to `bottom`; alone it moves an existing tail). `bad_params` for a negative or
  non-finite length, a length not shorter than its side of the label (also when a later size
  change would make it so), `tail_side` without a tail or with length 0. The file loader
  (`validate_label`) refuses the same.
- **Not with a length fit.** A tail and an active `fit_length` (ADR-0050, continuous media)
  exclude each other: `bad_params` with `param` `fit_length` or `tail_length_mm`. A fitted
  label has no fixed end to put a tail on, and wrap labels are die-cut.
- **Turns with the paper.** `doc.rotate_label` turns the side with the label (clockwise:
  top → right → bottom → left), with or without `rotate_content`. `paper.apply` keeps a tail
  that still fits and removes one that does not, with a warning.
- **`doc.check`.** Rule `in_tail` (warning): one issue per visible element whose rotated box
  overlaps the tail by more than 0.01 mm. A box that ends on the tail's edge is not reported.
- **Editors.** The studio canvas (`canvas.rs`), Android `LabelCanvas` and iOS `LabelCanvas`
  shade the tail gray with a dashed line where the content area ends. The studio label tab
  (`inspector::label_tab`), Android and iOS `LabelSettingsSheet` have a "Cable tail" switch
  (default length a third of the height, whole mm), the side and the length; it is hidden
  while the length is fitted. No FFI method changed (ADR-0042).
- **Templates.** `cable-wrap` is now 12 × 60 mm with a 20 mm bottom tail; its 12 × 40 mm
  design is unchanged. A `std:12x60` paper was added so the starter matches the paper library.
  The other cable starters are flat or fold-over (`cable-flag` folds around the cable at its
  dashed line) and have no blank end, so they keep their layout.

## Consequences
- The schemas of `doc.set_label` and of the document changed. `API_VERSION` stays 3: there is
  no release tag yet, and the hash pinned in `crates/core/tests/it/schema.rs` is updated.
- A Labely from before this change refuses a file with `tail` (unknown field).
- #227 maps NiimBlue directly (see the update below).
- Papers have no tail: `paper.add` from a label and the paper library ignore it.
- The mobile orientation switch and the iOS size editor set width and height directly, so the
  tail keeps its side; a size the tail no longer fits is refused with the engine's message.
- The rows are not in `design/labely-mobile.figcraft`; they reuse the sheets' switch, menu and
  length rows. *Unverified* on a phone and on real cable stock.

## Update 2026-12-15: NiimBlue import (#227)
`crates/core/src/file/niimblue.rs` keeps the tail instead of dropping it with a warning:
- `tailPos` `right`, `bottom`, `left`, `top` map to the same `side` as the canvas is drawn. A
  missing `tailPos` is `right`, NiimBlue's schema default. Another value warns and uses `right`.
- `tailLength` is in dots like `size`, inside it, and converts with the same dpi to
  `length_mm`. A length of 0, below 0 or not a number means no tail, without a warning.
- The tail is set before the importer's `rotate_label` for `printDirection: left`, so it turns
  with the label (a drawn `right` tail prints at the `bottom`).
- A tail not shorter than its side leaves NiimBlue no room for content and would be refused
  by the label validation. It is dropped with the warning "the cable label tail was dropped:
  it is not shorter than the label"; the label keeps its size. Clamping was rejected: it would
  invent a tail length the user never chose.
- Content NiimBlue kept out of its tail stays out of Labely's, so `doc.check` reports no
  `in_tail`. Test: `crates/core/tests/it/niimblue.rs` with the fixture
  `crates/core/tests/fixtures/niimblue/cable_40x12_tail.json`.
