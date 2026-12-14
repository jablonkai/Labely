# Dutch (`nl`) style guide

Read the surrounding `nl` entries first and reuse their words.

## Register and grammar

- Address the user informally (je/jouw), as Apple and Google do in Dutch: `Kies een printer`,
  `Tik op een element…` (mobile), `Klik…`, `Sleep…` (studio). Never `u`.
- Menu, button and toggle labels use the infinitive, on every surface (studio, Android, iOS),
  so the three read the same: `Openen…`, `Opslaan`, `CSV toevoegen…`, `PNG exporteren…`,
  `Record zoeken…`, `Annuleren`. Hints, tips and descriptions are full sentences in the
  imperative: `Zoek opnieuw: …`, `Controleer of de printer aan staat.` Keep the trailing `…`
  when English has it (it means "opens a dialog").
- No English-style title case; capitalise only the first word (also for the iOS App Intents
  titles: `Label afdrukken`).
- Compounds are written as one word: `labelprinter`, `printerinstellingen`, `afdrukwachtrij`.
  Join a code or name with a hyphen: `QR-code`, `2D-code`, `CSV-bestand`, `RFID-tag`,
  `MCP-server`, `.labely-bestand`, `B21 Pro-simulator`, `${applicationName}-printer`.
- With a placeholder, put the noun first so no inflection is needed: `Kolom %1$s`,
  `Gevuld uit kolom %1$s`, `Record { $record } van { $count }`.
- Use the typographic apostrophe `’` (`foto’s`, `pagina’s`, `menu’s`), so Android needs no
  `\'` escape. Quotes stay `“…”` as in English.

## Plurals

CLDR categories for Dutch are `one` and `other`, as in English. Unlike Hungarian, the noun
changes after a number: `1 label` / `{ $count } labels`, `1 kolom` / `{ $count } kolommen`,
`1 sjabloon` / `%1$d sjablonen`, `1 pagina` / `%1$lld pagina’s`. Keep every `one`/`other`
branch and the `*[other]` default in Fluent.

## Glossary

| EN | NL | EN | NL |
|---|---|---|---|
| label | label (het) | template | sjabloon (het), sjablonen |
| printer | printer | paper / roll | papier / rol |
| element | element | record / column | record / kolom |
| barcode | streepjescode | QR / 2D code | QR-code / 2D-code |
| application identifier (GS1 AI) | AI (application identifier) | check digit | controlecijfer |
| print | afdrukken | print history | afdrukgeschiedenis |
| print job / queue | afdruktaak / wachtrij | copies | exemplaren |
| serial number (counter) | volgnummer | serial number (device) | S/N |
| hex / letters (serial format) | hex / letters | restart (serial, per record) | opnieuw beginnen (bij elk record) |
| attach (data file) | toevoegen | bind / link | koppelen (gekoppeld, ontkoppelen) |
| loaded (paper) | geplaatst | density / darkness | dichtheid |
| undo / redo | Ongedaan maken / Opnieuw | select all | Alles selecteren |
| open / save / close | Openen / Opslaan / Sluiten | starter / mine | Start / Eigen |
| layer / properties | laag / eigenschappen | snap | magnetisch uitlijnen |
| bring to front / back | Naar voorgrond / Naar achtergrond | forward / backward | Naar voren / Naar achteren |
| mirror copy | spiegelkopie | offset | verschuiving |
| icon (element) | symbool | border | rand |
| agents / assistants | agents / assistenten | appearance | weergave |
| margin (blank space) | marge | length (of a label) | lengte |
| sheet (of labels, A4/Letter) | vel met labels | gap (between labels on a sheet) | ruimte |
| tail (of a cable label) | staart | cable label | kabellabel |
| contact (address book) | contact | vCard file | vCard-bestand |
| content type (2D code) | inhoudstype | network name (Wi-Fi SSID) | netwerknaam |

Product names, units and codes (QR, EAN, BLE, RFID, PDF, CSV, mm, dpi) stay as they are.
