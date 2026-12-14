# ADR-0056: More barcode symbologies and a GS1 AI helper

- Status: proposed
- Date: 2026-12-14

## Context
Labely drew 13 1D and 4 2D symbologies (issue #220). GS1 data had to be typed as bracketed
application identifiers (AIs); `gs1_element_string` in `crates/render/src/codes.rs` only knew
which AIs have a predefined length, and the studio checked nothing but EAN/UPC check digits.
The candidates by demand were GS1 DataMatrix, GS1 QR, ITF-14 with bearer bars, GS1 DataBar,
MSI, Micro QR and MaxiCode.

The encoder is rxing 0.9.4, the latest release on crates.io (2026-11-08). Its
`MultiFormatWriter` encodes EAN-8/13, UPC-A/E, QR, Code 39/93/128, ITF, PDF417, Codabar,
DataMatrix, Telepen and Aztec. It has readers, but no writers, for GS1 DataBar (RSS-14,
Expanded), MaxiCode and Micro QR, and no MSI at all. Its DataMatrix compact encoder and its QR
encoder take a `Gs1Format` hint: FNC1 in first position, and ASCII GS (0x1D) as the field
separator. Rejected new dependencies: `zint-sys` (C bindings, last release 2024-03, a C build
for Android and iOS) and `barcoders` (none of the missing symbologies). The `qrcode` crate draws
Micro QR, but a dependency for one symbology is not worth it.

## Decision
- **Added symbologies.** `Symbology1d`: `itf14`, `msi` (one mod-10 check digit), `msi_1010`
  (two mod-10 digits) and `msi_plain`. `Symbology2d`: `gs1_data_matrix` and `gs1_qr`.
  - *ITF-14* is rxing's ITF of 13 digits and the GS1 check digit (added when left out, checked
    when given), drawn by the renderer inside a bearer-bar frame 3 modules thick with a
    10-module quiet zone inside it (`ITF14_BEARER`, `ITF14_QUIET` in `crates/render/src/lib.rs`).
    `doc.check` asks for no outer quiet zone. Plain `itf` keeps no bearer bars.
  - *MSI* is a small hand encoder in `codes.rs` (`msi_modules`): start `110`, each digit four
    bits with 0 = `100` and 1 = `110`, stop `1001`, the Luhn-style mod-10 check digit.
  - *GS1 DataMatrix* uses rxing's compact encoder (`DataMatrixCompact`, `Gs1Format`, square);
    *GS1 QR* its QR encoder with `Gs1Format`. Both get the element string with GS separators.
- **Left out.** GS1 DataBar: no encoder in rxing, and its width patterns come from a
  combinatorial algorithm that is not "simple and verifiable". Micro QR: no encoder in rxing,
  and a hand encoder would repeat the QR machinery (Reed–Solomon, masks, format bits). MaxiCode:
  no encoder, hexagonal modules the square-dot renderer does not draw, and Reed–Solomon modes.
  MSI mod 11: the weighting differs between IBM and NCR and a remainder of 10 has two
  conventions. Telepen, which rxing can draw, was not asked for.
- **One GS1 path** (`crates/core/src/gs1.rs`). `parse` reads bracketed data (`\(` and `\)`
  escape a bracket in a value) or a raw element string with GS separators; `validate` checks a
  field; `check` returns every problem; `build` writes bracketed data from fields;
  `element_string(data, sep)` gives the encoders the AIs and values with `sep` after each value
  whose AI has no predefined length. GS1-128 adds rxing's FNC1 in front and uses FNC1 as `sep`;
  GS1 DataMatrix and GS1 QR use GS. A data error stops the encoding of all three.
- **The AI table** is one const table (`TABLE`): AI, title key, English title and the value's
  parts (digits or GS1 character set 82, fixed or variable length, mod-10 check digit, `YYMMDD`
  with day 00, `YYMMDDHH`, `MMSS`). Decimal AIs are one row with the highest decimal digit
  (`310n` is `3100`–`3105`, `39xn` goes to 9). It covers 00, 01, 02, 10–17, 20–22, 30, 37,
  240, 241, 250, 251, 310n–316n, 320n, 330n–337n, 340n, 390n–393n, 400–403, 410–417, 420–422,
  8003, 8004, 8008, 8020 and 90–99. It is written from the rules of the GS1 General
  Specifications (the AI definitions in section 3 and the predefined-length table), not taken
  from another project. ISO country and currency codes (421, 422, 391n, 393n) are checked as
  three digits only. An AI outside the table encodes with a warning; its characters, a
  predefined length and 90 characters at most are checked.
- **Problems** have a `kind` (`syntax`, `unknown_ai`, `length`, `digits`, `charset`,
  `check_digit`, `date`), the `ai`, the `expected` length, digit or format, and an English
  `message` such as `AI (01) check digit should be 3, not 4`.
- **`doc.check`** has the rule `gs1_data` for `gs1_128`, `gs1_data_matrix` and `gs1_qr`: an
  error per broken field, a warning for an AI outside the table, the message in `detail`. It
  replaces `encode_failed` for that element. MSI is not decoded back, so `code_unreadable`
  skips it (`Symbology1d::decodable`).
- **Commands `gs1.parse` and `gs1.build`.** Queries without a document: data → fields with
  titles and problems, or fields → bracketed data and problems. Agents check GS1 data before
  `element.set_props`; the UIs need no GS1 logic of their own.
- **Studio.** A "GS1 fields" section for GS1 codes in the inspector: one row per AI with a
  picker of the table's AIs (localised titles), the decimal digit for `310n`-style AIs, the
  value, move up, move down and remove, a status line per field from `gs1::validate`, and
  "Add field". Every change writes `gs1::build` to `data` with `element.set_props`. The
  symbology list gains ITF-14 and the MSI variants; the 2D picker lists the schema's values.
- **Phones.** Android and iOS list and draw the new symbologies. A GS1 field list on a phone
  would be a new sheet that the design does not have, so the phones edit the bracketed string
  and show the engine's problem live: the scratch-document check that already tests every code
  value now treats an error-level `gs1_data` like `encode_failed`, and the value is not applied.
  The text is the engine's English message, as for other encode errors. Android maps scanned
  `ITF_14` to `itf14`, `]d2` to `gs1_data_matrix` and `]Q3` to `gs1_qr`; iOS maps `.itf14` to
  `itf14` (Vision gives no symbology identifier for the GS1 2D codes).

## Consequences
- The symbology enums and two commands change the schema hash; `API_VERSION` stays 3, as no
  release is tagged since the last bump. 2 commands added.
- Tests: decode round-trips with rxing for ITF-14, GS1 DataMatrix and GS1 QR, with the ISO/IEC
  15424 identifiers `]d2` and `]Q3` read back; structural tests of the MSI patterns and check
  digits; the AI rules in `gs1.rs`; one new render golden (`codes_more_203`), existing goldens
  unchanged.
- *Unverified:* MSI and the ITF-14 frame on a real scanner, and GS1 data scanned by the phone
  cameras (zxing-cpp, Vision).
- The studio's AI titles are translated by the team, not taken from the GS1 member
  organisations' official translations; a native review is open.
