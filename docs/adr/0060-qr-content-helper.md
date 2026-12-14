# ADR-0060: A content helper for Wi-Fi, contact and link codes

- Status: proposed
- Date: 2026-12-14

## Context
A 2D code's content was a raw text field (issue #226). A Wi-Fi, contact or e-mail code needed
the user to know the `WIFI:T:WPA;S:…;P:…;;` or vCard syntax and its escaping. The studio had a
section only for 1D barcodes and for GS1 data (ADR-0056); the phones' code sheets had one value
field. The "wifi" starter held a hand-written Wi-Fi string.

The written forms are public conventions: the Wi-Fi string of the ZXing project, vCard 3.0
(RFC 2426), `mailto:` (RFC 6068), `tel:` (RFC 3966) and `SMSTO:`. Rejected: MECARD as the
contact default. It is shorter, but vCard is what the iOS and Android cameras read most
reliably, and Labely already reads vCards (ADR-0055).

## Decision
- **One core module, `crates/core/src/qr.rs`.** `Content` is a flat struct: `kind` (text, url,
  wifi, contact, email, phone, sms) and the fields `text`, `url`, `ssid`, `password`,
  `security`, `hidden`, `name`, `organisation`, `phone`, `email`, `address`, `subject` and
  `message`. Only the fields of `kind` are used. A flat shape keeps one params schema for agents
  and one plain JSON object for the phones. `build` writes the string, `parse` reads it back,
  `check` returns field problems.
- **Formats.**
  - *Wi-Fi:* `WIFI:T:<WPA|WEP|nopass>;S:<ssid>;P:<password>;H:true;;`. `\ ; , : "` are escaped
    with a backslash in S and P. `P` is left out for `nopass`, `H` unless hidden. WPA3 is
    written as `T:WPA`: the iOS camera and older Android readers do not know `T:SAE`, and WPA
    networks in transition mode accept it. `T:SAE`, `WPA2` and `WPA3` are read as WPA. A name
    of only hex digits is not quoted.
  - *Contact:* vCard 3.0 with `N` (the whole name as the family name), `FN`, `ORG`, `TEL`,
    `EMAIL` and `ADR` (the address in the street part), escaping `\ , ;` and line breaks.
    Lines end in LF; ZXing, iOS and Android read it. Reading reuses `vcard::parse`. MECARD is
    read too.
  - *E-mail:* `mailto:<address>?subject=…&body=…`, percent-encoded as UTF-8, with CRLF line
    breaks in the body. `MATMSG:` is read too.
  - *Phone:* `tel:` with the spaces removed. *SMS:* `SMSTO:<number>:<message>`, which iOS and
    Android cameras read; `sms:…?body=` is read too.
  - *Link:* the address trimmed, `https://` in front when it has no `scheme://` (or `mailto:`,
    `tel:`, `sms:`, `geo:`, `market:`). Data reads back as a link only when it is `http(s)://`
    without spaces.
  - *Text:* as is. Any data that is none of the forms above is text.
  - `{{bindings}}` are copied without escaping, so a bound value is not escaped at print time.
- **No silent loss.** `parse` also returns `exact`: building the read fields gives the data
  back unchanged. The editors write `data` only when a field is edited, never when the data is
  read or the type is switched; when `exact` is false they say that an edit rewrites the content
  in the standard form.
- **Checks.** Errors: an empty required field (`empty`), an e-mail address that is not
  `name@domain.tld` (`email`, a light check), a phone number with other characters than
  digits, `+`, `*`, `#` and separators (`phone`). Warnings: a network name over 32 bytes
  (`ssid_length`), a WPA password not 8–63 characters or a WEP key not 5/13 characters or 10/26
  hex digits (`password_length`). Values with bindings are not checked. Problems never stop a
  write; the encoder's own check still does on the phones.
- **Commands `qr.parse` and `qr.build`.** Queries without a document, as `gs1.parse` and
  `gs1.build`: `qr.parse {data}` → `{content, exact, ok, problems}`, `qr.build {kind, …}` →
  `{data, ok, problems}`. Two commands rather than one `code.content` with a mode, because
  their params and results differ and the pair mirrors the GS1 helper agents already know. The
  `qr` area names the convention's origin; the helper serves QR, Data Matrix and Aztec
  (`qr::offered_for`). PDF417 is left out (phone cameras do not read content types from it),
  and the GS1 codes keep the GS1 helper.
- **Studio.** A "Content type" section in the inspector for those symbologies: a type picker
  and the type's fields with their problem lines, the Wi-Fi security as a segmented control and
  "Hidden network" as a switch. The fields live in egui temporary memory per element while the
  data is the one the section last saw, so a phone number keeps its spaces while typing. Every
  edit is one coalesced `element.set_props` of `data`.
- **Phones.** Android `CodeSheet` and iOS `BarcodeSheet` show the same type picker (chips) for
  those symbologies. Text keeps the existing value field; the other types show their fields
  with the existing field style, the problems below, and the Wi-Fi security and hidden switch
  in a list group. A field commits on Done or when it loses focus, calls `qr.build` and applies
  the data through the existing encode check. No FFI method was added (ADR-0042). The mobile
  design (`design/labely-mobile.figcraft`) has no screen for this; the sheets reuse the rows and
  chips of the code sheet.
- **Wi-Fi starter.** Its data is exactly `qr::build` of network `MyNetwork`, password
  `secret123`, WPA; a test pins it, so the helpers open it as Wi-Fi fields. Its look is
  unchanged.

## Consequences
- Two commands change the schema hash; `API_VERSION` stays 3, as no release is tagged since
  the last bump.
- Tests: builders and readers for every type with `\ ; , : "`, newlines and non-ASCII, the
  readers of other writers, the checks, the commands, the starter; a rendered Wi-Fi string
  decoded by rxing from QR, Data Matrix and Aztec; a studio UI test; Android (Robolectric) and
  LabelyKit tests on the real engine.
- *Unverified:* the strings scanned by real iOS and Android cameras.
- A scanned code fills only the raw value field, which shows for the text type.
