# Batch examples

Send each example as the arguments of `command_batch`, or as the `steps` of a
`labely run --script` file. Create the document first, for example with
`document_new {"width_mm": 50, "height_mm": 30, "printer_model": "niimbot.b21_pro"}`.

## Shipping label: text, Code128 and QR

```json
{"label": "shipping label", "steps": [
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 1.5, "width_mm": 46, "height_mm": 7,
    "text": "ACME Parts", "font_size_pt": 14, "bold": true, "align": "center"}},
  {"id": "element.add_barcode", "params": {"x_mm": 3, "y_mm": 10, "width_mm": 28, "height_mm": 14,
    "data": "LBL-0042", "symbology": "code128"}},
  {"id": "element.add_code2d", "params": {"x_mm": 35, "y_mm": 10, "width_mm": 13, "height_mm": 13,
    "data": "https://example.org/p/42"}},
  {"id": "element.add_line", "params": {"x_mm": 2, "y_mm": 9, "width_mm": 46, "height_mm": 0, "stroke_mm": 0.3}}
]}
```

## GS1 DataMatrix from AI fields

`gs1.build` checks each AI and returns the bracketed data; `$0.data` passes it on.

```json
{"steps": [
  {"id": "gs1.build", "params": {"fields": [
    {"ai": "01", "value": "09501101530003"}, {"ai": "17", "value": "271231"},
    {"ai": "10", "value": "LOT7"}]}},
  {"id": "element.add_code2d", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 16, "height_mm": 16,
    "data": "$0.data", "symbology": "gs1_data_matrix"}}
]}
```

## Using results: style the element you just added

```json
{"steps": [
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 30, "height_mm": 6, "text": "Fragile"}},
  {"id": "element.set_props", "params": {"id": "$0.id", "props": {"bold": true, "invert": true}}},
  {"id": "element.duplicate", "params": {"id": "$0.id", "dx_mm": 0, "dy_mm": 8}},
  {"id": "element.set_props", "params": {"id": "$last.id", "props": {"text": "This side up"}}},
  {"id": "selection.set", "params": {"ids": ["$0.id", "$2.id"]}}
]}
```

## Variables: one layout, many values

```json
{"steps": [
  {"id": "variable.set", "params": {"name": "name", "value": "Ada Lovelace"}},
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 46, "height_mm": 10,
    "text": "Hello, {{name}}", "fit": "shrink"}}
]}
```

To print the label for someone else without changing the document, give the value to the job:
`print.submit {"variables": {"name": "Grace Hopper"}}`. `export.png`, `export.pdf` and
`render.preview` take `variables` too. From a shell:
`labely print badge.labely -p ble:<id> --var "name=Grace Hopper"`.

To have the print dialogs ask for it, mark the variable:
`variable.set {"name": "name", "value": "Ada Lovelace", "ask_at_print": true, "prompt": "Name on the badge"}`.

## Data merge: one label per CSV row, with a serial

```json
{"steps": [
  {"id": "data.attach_csv", "params": {"text": "name,sku,qty\nApple,A-1,2\nPear,P-7,1\n"}},
  {"id": "data.set_serial", "params": {"start": 1, "digits": 4, "prefix": "N"}},
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 30, "height_mm": 8,
    "text": "{{name}} · {{serial}}", "fit": "shrink"}},
  {"id": "element.add_barcode", "params": {"x_mm": 2, "y_mm": 12, "width_mm": 40, "height_mm": 12,
    "data": "x"}},
  {"id": "data.bind", "params": {"id": "$3.id", "column": "sku"}}
]}
```

### Optional columns

`line2` and `phone` are empty in some rows. The empty address line is dropped, the phone
caption is left out, and the quantity is padded (binding modifiers, ADR-0049):

```json
{"steps": [
  {"id": "data.attach_csv", "params": {"text": "name,line2,city,phone,qty\nAda,Suite 4,London,555,7\nBob,,Paris,,12\n"}},
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 46, "height_mm": 14,
    "text": "{{name|upper}}\n{{line2|skipline}}\n{{city}}", "fit": "shrink"}},
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 17, "width_mm": 30, "height_mm": 5,
    "text": "Tel: {{phone}}"}},
  {"id": "element.set_props", "params": {"id": "$2.id", "props": {"hide_when_empty": true}}},
  {"id": "element.add_text", "params": {"x_mm": 34, "y_mm": 17, "width_mm": 14, "height_mm": 5,
    "text": "{{qty:04}}"}}
]}
```

Use `{"path": "items.csv"}` or `data.attach_xlsx {"path": "items.xlsx", "sheet": "Stock"}` for
files. Check a record with `data.preview_record {"record": 2}` or `render.preview
{"record": 2}`, then print after the batch:

- `print.submit {}` prints every record, one label each.
- `print.submit {"records": "2,5-9"}` prints a selection (1-based, in that order).
- `print.submit {"copies_column": "qty"}` takes each record's copies from a column; 0 skips it.
- Without data, `print.submit {"count": 20}` prints 20 labels and the serial advances on each.
- `print.submit {"offset_x_mm": 0.5, "mirror": true}` shifts the print 0.5 mm right and mirrors it,
  for example on transparent film. `rotate_180` turns the print for the other output direction.

The serial is the label's position in the job, so `records: "5-9"` numbers them from `start`.
With `data.set_serial {"restart": "record"}` the serial counts the copies of each record
instead: `copies_column` 3 gives 1, 2, 3 and the next record starts at 1 again. `kind`
writes it as hex (`hex_upper`, `hex_lower`) or letters (`alpha_upper`: A … Z, AA …).

### Tape labels as long as their text

A 12 mm continuous tape with one line of text along the feed. Each label ends 3 mm after its
text, between 15 and 150 mm (ADR-0050):

```json
{"steps": [
  {"id": "doc.new", "params": {"width_mm": 12, "height_mm": 60, "media": "continuous"}},
  {"id": "doc.set_label", "params": {"fit_length": true, "fit_min_mm": 15, "fit_max_mm": 150,
    "fit_margin_mm": 3}},
  {"id": "data.attach_csv", "params": {"text": "name\nRouter\nPatch panel B rack 4\n"}},
  {"id": "element.add_text", "params": {"x_mm": -64, "y_mm": 69, "width_mm": 140, "height_mm": 8,
    "rotation_deg": 90, "text": "{{name}}", "font_size_pt": 16}}
]}
```

The box is 140 mm long so the longest name fits; turned 90° about its centre it runs from 3 to
143 mm along the tape. `render.preview {"record": 1}` and `{"record": 2}` return rasters of
different `height_dots`, and `print.submit {}` feeds each label at its own length.

### Address labels from contacts

The address starter is bound to the vCard columns; attaching a `.vcf` export replaces its
sample record with one record per contact (ADR-0055). Empty organisation, street or country
lines are dropped (`|skipline`):

```json
{"steps": [
  {"id": "template.new", "params": {"ref": "starter:contact-address"}},
  {"id": "data.attach_vcard", "params": {"path": "contacts.vcf"}}
]}
```

Contacts can also come inline, as the phones send picked contacts:

```json
{"id": "data.attach_vcard", "params": {"text": "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ada Lovelace\r\nADR:;;12 Sample Street;London;;N1 1AA;UK\r\nEND:VCARD\r\n"}}
```

The columns are `name`, `organisation`, `street`, `postcode`, `city`, `region`, `country`,
`phone` and `email`.

## Best-before label with a date offset

```json
{"steps": [
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 46, "height_mm": 8,
    "text": "Packed {{now:%d.%m.%Y}}"}},
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 12, "width_mm": 46, "height_mm": 8,
    "text": "Best before {{now+14d:%d.%m.%Y}}", "bold": true}}
]}
```

Set `variable.set {"name": "now", "value": "2026-12-01"}` to preview a fixed date.

## Table with a merged header

```json
{"steps": [
  {"id": "element.add_table", "params": {"x_mm": 2, "y_mm": 2, "width_mm": 46, "height_mm": 26,
    "cells": [["Nutrition per 100 g"], ["Energy", "{{kcal}} kcal"], ["Fat", "{{fat}} g"]]}},
  {"id": "element.table_edit", "params": {"id": "$0.id",
    "edit": {"op": "merge", "row": 0, "col": 0, "rows": 1, "cols": 2}}},
  {"id": "element.table_edit", "params": {"id": "$0.id",
    "edit": {"op": "set_cell", "row": 0, "col": 0, "bold": true, "invert": true}}},
  {"id": "element.table_edit", "params": {"id": "$0.id",
    "edit": {"op": "resize_column", "at": 0, "width": 2}}}
]}
```

Cells take bindings like any text and shrink to fit. Sizes are relative weights, so resizing the
element scales the whole table.

## Recreate a code from a photo

```json
{"steps": [
  {"id": "code.decode", "params": {"path": "photo.jpg"}},
  {"id": "element.add_code2d", "params": {"x_mm": 10, "y_mm": 3, "width_mm": 24, "height_mm": 24,
    "data": "$0.codes.0.text", "symbology": "$0.codes.0.symbology"}}
]}
```

If `codes[0].kind` is `barcode`, use `element.add_barcode` instead.

## Non-atomic: keep going after a failing step

```json
{"atomic": false, "stop_on_error": false, "steps": [
  {"id": "element.move", "params": {"id": 999, "x_mm": 0, "y_mm": 0}},
  {"id": "element.add_text", "params": {"x_mm": 2, "y_mm": 14, "width_mm": 30, "height_mm": 6, "text": "still added"}}
]}
```

Step 0 fails with `not_found`, and step 1 still runs. Each step reports its own
`{ok, result | error}` in `results`. In a non-atomic batch every successful step is its own
undo step.

## Save and export: after the batch, or non-atomic

An atomic batch refuses `doc.save`, `export.*` and every other step it cannot roll back (the
list is in [tools.md](tools.md#atomic-batches)). Build the label in an atomic batch, then save
and export with single calls or a non-atomic batch:

```json
{"atomic": false, "steps": [
  {"id": "doc.save", "params": {"path": "label.labely"}},
  {"id": "export.png", "params": {"path": "label.png"}}
]}
```

### Address labels on an A4 sheet

A 63.5 × 38.1 mm label, one per CSV row, on A4 sheets of 3 × 7 stickers with 2.5 mm between
the columns. The first three stickers of the first sheet are used already (ADR-0052):

```json
{"atomic": false, "steps": [
  {"id": "doc.new", "params": {"width_mm": 63.5, "height_mm": 38.1}},
  {"id": "data.attach_csv", "params": {"text": "name\nAda\nBob\nCy\n"}},
  {"id": "element.add_text", "params": {"x_mm": 4, "y_mm": 4, "width_mm": 55, "height_mm": 10,
    "text": "{{name}}"}},
  {"id": "export.pdf", "params": {"path": "labels.pdf", "sheet": {"page": "a4", "rows": 7,
    "columns": 3, "margin_top_mm": 15.15, "margin_left_mm": 7.25, "gap_x_mm": 2.5, "start": 4}}}
]}
```

The result reports `pages` (sheets), `labels` and the `sheet` layout used. Leave `rows`,
`columns` and the margins out to fill and centre the page. A grid that does not fit the page
is refused with `bad_params`. Print the PDF at 100 %, without "fit to page".

Data that is invalid for the symbology (for example letters in an EAN-13) is accepted when the
element is added. `check` reports it as `encode_failed`, so run `check` before printing.
