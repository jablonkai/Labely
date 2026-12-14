# ADR-0055: vCard files and contacts as a data source

- Status: proposed
- Date: 2026-12-14

## Context
Address labels needed a spreadsheet (issue #219). A vCard file, the format every address book
exports, and the phone's own contacts could not be used. The data source of a document is one
embedded table (ADR-0014) filled by `data.attach_csv` and `data.attach_xlsx`; the binding
modifiers of ADR-0049 already drop empty lines of a merged address.

vCard comes in three versions that exporters still write: 2.1 (Android and old Outlook, with
quoted-printable values and `CHARSET`), 3.0 (Apple Contacts, Google Contacts) and 4.0. Rejected:
a vCard crate. The maintained ones parse far more than a label needs (photos, time zones,
`vcard4` validation) and are strict, so a slightly odd export would fail as a whole. The
subset an address label needs is about 500 lines of reader. Rejected: detecting vCard inside
`data.attach_csv`. Its params (`delimiter`, `header`) mean nothing for vCard and a separate
command keeps the schema honest.

## Decision
- **`data.attach_vcard`.** An edit like `data.attach_csv`: `path` or `text`, exactly one. The
  path goes through `Ctx::check_path` (ADR-0012) and the 32 MiB limit of `read_file`; inline
  text has the same limit. It returns the `DataSummary` of the other attach commands and
  replaces the data source with a warning. Text without any `BEGIN:VCARD` is `bad_params`.
- **Fixed columns.** `name`, `organisation`, `street`, `postcode`, `city`, `region`, `country`,
  `phone`, `email` (`labely_core::vcard::COLUMNS`), plain words so they bind as `{{city}}`.
  `region` (state, province) is added to the issue's set: US, Canadian and Australian
  addresses need it. One record per card.
- **Mapping.** `name` is `FN`, else `N` as prefix, given, additional, family, suffix.
  `organisation` is the `ORG` components joined with `, `. `street` is the street, extended
  address and PO box of `ADR`, one per line; a multi-line street keeps its line breaks, so a
  text bound to it grows by those lines. `TEL` drops a `tel:` and `EMAIL` a `mailto:` prefix.
- **Which address.** The preferred one (`TYPE=pref`, a bare 2.1 `PREF`, or the lowest
  `PREF=n` of 4.0), else the first in the file. `HOME` and `WORK` do not rank: the file's
  order and the preference are what the address book shows. The same holds for `TEL` and
  `EMAIL`.
- **Reader** (`crates/core/src/vcard.rs`, hand-written, no new dependency). Decodes UTF-8 with
  or without a BOM, UTF-16 with a BOM, else Latin-1. Unfolds lines that start with a space or
  a tab, joins quoted-printable soft line breaks, decodes quoted-printable with `CHARSET`
  UTF-8 or ISO-8859-1/Windows-1252, strips `group.` prefixes, unescapes `\,` `\;` `\n` `\\`,
  and ignores the cards nested in a 2.1 `AGENT`. Property names and `BEGIN`/`END` are case
  insensitive.
- **Untrusted input.** A logical line is kept up to 16 KiB: a longer inline photo is dropped
  without a word, a longer name, address, phone or e-mail skips its card with a warning. At
  most 10 001 cards are read, so more than the 10 000 records of a data source fail as for
  CSV. A card with a line that is not a property, an empty card and a card without `END:VCARD`
  are skipped with a warning (the first 20, then a count). Nothing panics.
- **Starter `contact-address`** (Shipping, 50 × 30 mm on the B21 Pro like `address`): the
  name in bold, then `{{organisation|skipline}}`, `{{street|skipline}}`,
  `{{postcode|skipline}} {{city|skipline}}`, `{{region|skipline}}` and
  `{{country|skipline}}`. It embeds one sample record with the vCard columns, so it previews
  and passes `doc.check`; attaching contacts replaces it.
- **CLI, MCP, watch folder.** A `.vcf` or `.vcard` extension picks `data.attach_vcard` for
  `--data`, the watch folder (which now takes `.vcf` files) and the `data` of `POST /print`.
- **Studio.** `data.attach_vcard` is in the Data menu ("Attach contacts (vCard)…"), the data
  pane's menu and its empty state; the file dialog offers `.vcf`.
- **Android.** The data panel and the data sheet have a Contacts button. On Android 17 and
  later it opens the contact picker (`ContactsPickerSessionContract.ACTION_PICK_CONTACTS`) for
  up to 100 contacts with the postal address, organisation, phone and e-mail fields; the
  session URI is read at once, grouped by `LOOKUP_KEY`. Before Android 17 it is `ACTION_PICK`
  of one `StructuredPostal` row, which grants that address and the contact's name. Neither
  needs `READ_CONTACTS`. The rows become vCard 3.0 text (`contactsToVcard` in `Contacts.kt`)
  for `data.attach_vcard {text}`. A picked `.vcf` file (by extension or a first line of
  `BEGIN:VCARD`) goes the same way.
- **iOS.** The data panel's empty state and menu have Contacts, which presents
  `CNContactPickerViewController` with several contacts; it needs no permission. The contacts
  become `ContactCard`s (LabelyKit) and vCard 3.0 text, read only from the keys the picker
  fetched. `CNContactVCardSerialization` is not used: it raises when a key was not fetched,
  and its output (photos, notes) would only be dropped again. The file picker takes `.vcf`.
- **Parity (ADR-0042).** Both phones send the same vCard text from the same fields: first
  address, first phone, first e-mail, organisation and department. No FFI method was added.
  The design has no contacts button; it reuses the secondary button and the label icon of the
  existing data panel, as there is no person icon in the design.

## Consequences
- A new command changes the schema hash; `API_VERSION` stays 3, as no release is tagged since
  the last bump. 1 command added, 51 starter templates.
- `{{postcode|skipline}} {{city|skipline}}` leaves a leading space when only the postcode is
  empty. Removing it needs a trim modifier, which ADR-0049 did not add.
- Not run: real exports from Apple Contacts, Google Contacts and an Android phone (the tests
  use fixtures written from RFC 2426, RFC 6350 and the vCard 2.1 specification), the Android
  contact picker on Android 17 and on an older release, and `CNContactPickerViewController` on
  an iPhone. Only the conversion of picked contacts is unit-tested on both phones.
- vCard values in other charsets than UTF-8 and Latin-1 (for example Shift-JIS) are read as
  UTF-8 with replacement characters.
