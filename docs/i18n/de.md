# German (`de`) style guide

Read the surrounding `de` entries first and reuse their words.

## Register and grammar

- Address the user formally (Sie), as macOS, Windows, Android and iOS do in German:
  `Wählen Sie eine Vorlage`, `Tippen Sie auf ein Element…` (mobile), `Ziehen Sie eine
  Spalte…` (studio). Never mix in `du`.
- Menu items, buttons and toggles are impersonal infinitive phrases, object first:
  `CSV anhängen…`, `Als PDF exportieren…`, `Datensatz suchen…`, `Alles auswählen`. Keep the
  trailing `…` when English has it (it means "opens a dialog").
- Hints and descriptions are full sentences with `Sie`, or short infinitive phrases for
  subtitles (`Ein Raster auf dem Etikett anzeigen`). App Intent descriptions use the third
  person (`Druckt ein gespeichertes Etikett…`).
- No English-style title case; capitalise the first word and every noun, as German requires.
  App Intent titles follow this too (`Etikett drucken`, not `Etikett Drucken`).
- Join a code or name to a noun with a hyphen: `QR-Code`, `CSV-Datei`, `RFID-Tag`,
  `MCP-Server`, `${applicationName}-Drucker`, `.labely-Datei`.
- Quotes are `„…“`; a space goes before `%` and between a number and its unit
  (`Akku 80 %`, `30 mm`), but not before `°`.
- Placeholders: put a column name after the noun
  (`Spalte %1$s`), and a count before it (`%1$d Etiketten`).
- Platform words: Paste is `Einsetzen` on macOS/iOS and in the studio (where `Einfügen` is
  the Insert menu), `Einfügen` on Android. Undo is `Widerrufen` on iOS, `Rückgängig` in the
  studio.

## Plurals

German uses the CLDR categories `one` and `other`, like English. Fluent selectors list
`[one]` and `*[other]`; Android `<plurals>` and xcstrings `variations.plural` list `one` and
`other`. The noun changes with the number (`1 Etikett`, `2 Etiketten`; `1 Datensatz`,
`2 Datensätze`), so both branches must be translated separately. Strings without a
selector in English (`{ $count } Datensätze`, `{ $count } Elemente ausgewählt`) use the
plural form.

## Glossary

| EN | DE | EN | DE |
|---|---|---|---|
| label | Etikett | template | Vorlage |
| printer | Drucker | paper / roll | Papier / Rolle |
| element | Element | record / column | Datensatz / Spalte |
| barcode | Barcode | QR / 2D code | QR- / 2D-Code |
| application identifier (GS1 AI) | Datenbezeichner, kurz AI | check digit | Prüfziffer |
| print | Drucken | print history | Druckverlauf |
| serial number | Seriennummer | attach | anhängen |
| hex / letters (serial format) | Hex / Buchstaben | restart (serial, per record) | neu beginnen (für jeden Datensatz) |
| undo / redo | Rückgängig (iOS: Widerrufen) / Wiederholen | select all | Alles auswählen |
| open / save / close | Öffnen / Speichern / Schließen | starter / mine | Start / Eigene |
| bind / unlink | verknüpfen / Verknüpfung lösen | layer | Ebene |
| print job / queue | Druckauftrag / Warteschlange | density (darkness) | Druckdichte |
| battery | Akku | grid / snap | Raster / einrasten |
| canvas | Arbeitsfläche | mirror copy | Spiegelkopie |
| agent / assistant | Agent / Assistent | spreadsheet | Tabelle |
| loaded (paper) | eingelegt | check (label) | Prüfung / prüfen |
| margin (blank space) | Rand | length (of a label) | Länge |
| sheet (of labels, A4/Letter) | Etikettenbogen | gap (between labels on a sheet) | Abstand |
| tail (of a cable label) | Wickelbereich | cable label | Kabeletikett |
| contact (address book) | Kontakt | vCard file | vCard-Datei |
| content type (2D code) | Inhaltstyp | network name (Wi-Fi SSID) | Netzwerkname (WLAN) |

Product names, units and codes (QR, EAN, BLE, RFID, PDF, CSV, MCP, mm, dpi) stay as they are.
