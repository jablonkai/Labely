# ADR-0059: Hex and letter serials; restart per record

- Status: proposed
- Date: 2026-12-14

## Context
Serials (ADR-0014) were decimal only and advanced once per label of a job; the copies of a
record were the same label. A serial could not count in letters (A, B … Z, AA) or hex, and
could not number the copies of each record and start again on the next (issue #223). The
feature matrix marked the vendor's serial "type" as not recovered. Brother P-touch Editor and
BarTender both offer letter and hex numbering.

Rejected: a separate `case` field next to `kind`. Case only matters for hex and letters, so
one enum is the smaller schema. Rejected: padding letters with `A`. In bijective base 26 `A`
is 1, not 0, so `AAB` would read as a different number than `B`.

## Decision
- **Two optional fields on `SerialSpec`** (`crates/core/src/document.rs`). `kind`:
  `decimal` (default), `hex_upper`, `hex_lower`, `alpha_upper`, `alpha_lower`. `restart`:
  `job` (default) or `record`. Both are left out of the file when they are the default, so
  files without them load unchanged and save byte-identical (test
  `serials_without_kind_and_restart_save_byte_identical` on `templates/asset-tag.labely`).
  `FORMAT_VERSION` stays 2.
- **One formula.** The value is `prefix + format(start + step × n) + suffix`, computed with
  saturating `i64` arithmetic, so no overflow and no panic. `SerialKind::format`:
  - *Decimal and hex:* the magnitude zero-padded to `digits`, with `-` before it when
    negative: start 255, digits 4 gives `00FF`, `0100` in `hex_upper`; `-0F` for −15.
  - *Letters:* spreadsheet columns, 1 = `A`, 26 = `Z`, 27 = `AA`, 702 = `ZZ`, 703 = `AAA`;
    `alpha_lower` writes `a … aa`. `digits` is not used. A value below 1 has no letters, so
    the serial shows only its prefix and suffix (a negative step can get there).
- **`n` and the copies.** With `restart: job`, `n` is the label's 0-based position in the job,
  as before: the record's position in the selection, or the `count` label; copies are the
  same. With `restart: record`, `n` is the 0-based copy of the record (`copies` or the
  `copies_column` cell), so a record with 3 copies shows 1, 2, 3 and the next record starts
  at 1 again. Without data, each of the `count` labels is a record. A record with 0 copies
  prints nothing; the job serial still counts its position, as before. `hide_when_empty`,
  `skipline`, fitted lengths (ADR-0050) and job variables (ADR-0048) do not touch the
  counter.
- **One place computes values.** `binding_values_at(doc, row, n, copy, now)`
  (`crates/core/src/commands/mod.rs`) calls `SerialSpec::value_at(n, copy)`. Print, the
  watch folder and `POST /print` (ADR-0051, through `print.submit`) pass the copy; previews,
  `export.png`, `export.pdf` (also on sheets, ADR-0052), `data.preview_record` and the
  studio canvas show copy 0. Exports have no copies, so a per-record serial shows its start
  on every record.
- **Copies become labels.** When any serial restarts per record, `plan_labels`
  (`crates/core/src/commands/device.rs`) expands every copy into a label of its own and
  sends the printer quantity 1, as for a non-uniform `copies_column`. The copies count
  towards the 5000-label job limit then.
- **Command.** `data.set_serial` takes `kind` and `restart`. `start` is a number or text in
  the kind, case-insensitive (`"AA"` = 27, `"ff"` = 255). `bad_params`: a start that is not
  in the kind or overflows, a letter start below 1, digits above 0 for letters (switching
  to letters without `digits` sets it to 0), and an unknown kind or restart.
- **Frontends.** The studio's serial row in the data panel has a kind picker and a "Restart
  for each record" checkbox, and disables digits for letters. Android's `SerialSheet`
  (`DataSheet.kt`) and iOS's `SerialSheet` (`DataPanel.swift`) add a kind menu row and a
  switch row, hide digits for letters, and show the first values from a local mirror of the
  formula (`Serial.value` in `engine/Models.kt` and LabelyKit `Models.swift`). They send
  `data.set_serial` through the engine; no FFI method was added (ADR-0042). The UIs take
  the start as a number.

## Consequences
- The command schema changed (`data.set_serial` params; the `copies` doc of
  `print.submit`). No release is tagged since the last bump, so `API_VERSION` stays 3; the
  schema hash in `crates/core/tests/it/schema.rs` is updated.
- The vendor's serial "priority" is still not recovered (UNCERTAIN), see
  `docs/feature-matrix.md`.
- Tests: core `serial_hex_values`, `serial_letter_values`, `serial_parse_kinds`,
  `serial_restart_per_record`, `serial_defaults_are_not_written`, the plan tests in
  `commands/device.rs`, `serial_kinds_and_restart` and
  `preview_record_shows_the_first_copy_of_a_per_record_serial` (`tests/it/data.rs`),
  `a_serial_restarting_per_record_renders_every_copy` (`tests/it/lazy_print.rs`); Android
  `GeometryTest.serialKindsCountLikeTheEngine` and `EditorArrangeTest`; LabelyKit
  `ArrangeTests.serialsCountLikeTheEngine` and `FeatureTests`. Not printed on hardware.
