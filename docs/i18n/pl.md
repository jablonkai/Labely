# Polish (`pl`) style guide

Read the surrounding `pl` entries first and reuse their words.

## Register and grammar

- Address the user informally (ty), as Apple and Google do in Polish: `Wybierz drukarkę`,
  `Kliknij…` (studio, Android), `Stuknij…` (iOS), `Przeciągnij…`. Capitalise `Twój`/`Twoje`
  when it addresses the user (`Twoje szablony`), as Polish system apps do.
- Menu items, buttons and commands are imperatives, not infinitives or `-anie` nouns:
  `Otwórz…`, `Zapisz jako szablon…`, `Dołącz plik CSV…`, `Znajdź rekord…`. Section titles and
  property names are nouns: `Kadrowanie`, `Wyrównanie`, `Historia drukowania`. Keep the
  trailing `…` when English has it (it means "opens a dialog").
- Confirmation titles are infinitive questions: `Usunąć szablon?`, `Wyczyścić historię?`.
  Status messages use the impersonal past: `Zapisano.`, `Wydrukowano: { $name }`.
- No English-style title case (also for App Intents titles); capitalise only the first word.
- Quotes are `„…”`. Adjectives agree with the noun they describe (`Pozioma` orientacja,
  `Przezroczysty` papier); keep the agreement when a label stands alone.
- Avoid inflecting placeholders: put them after a colon or a noun in the right case
  (`Połączono: { $name }`, `Kopia lustrzana elementu { $id }`, `w aplikacji ${applicationName}`).

## Plurals

Polish needs the CLDR categories `one`, `few`, `many` and `other`:

| Category | Numbers | Example |
|---|---|---|
| `one` | 1 | 1 etykieta |
| `few` | 2–4, 22–24, 32–34… | 3 etykiety |
| `many` | 0, 5–21, 25–31… | 5 etykiet |
| `other` | fractions | 1,5 etykiety (genitive singular) |

Every Fluent number selector, Android `<plurals>` and xcstrings `variations.plural` lists all
four, with `*[other]` as the Fluent default, even where English has only `one`/`other`. Where
English puts a bare `{ $count }` before a noun, use a selector or a `noun: { $count }` form
(`Zaznaczono: { $count }`, `Wydruki: { $count }`).

## Glossary

| EN | PL | EN | PL |
|---|---|---|---|
| label | etykieta | template | szablon |
| printer | drukarka | paper / roll | papier / rolka |
| element | element | record / column | rekord / kolumna |
| barcode | kod kreskowy | QR / 2D code | kod QR / kod 2D |
| application identifier (GS1 AI) | identyfikator zastosowania (AI) | check digit | cyfra kontrolna |
| print | drukowanie, Drukuj | print history | historia drukowania |
| print job / queue | zadanie drukowania / kolejka | serial number | numer seryjny |
| hex / letters (serial format) | szesnastkowo / litery | restart (serial, per record) | zaczynaj od nowa (dla każdego rekordu) |
| attach | dołącz | bind / link | powiąż |
| undo / redo | Cofnij / Ponów | select all | Zaznacz wszystko |
| open / save / close | Otwórz / Zapisz / Zamknij | starter / mine | Gotowe / Moje |
| layer | warstwa | properties | właściwości |
| crop | kadrowanie | snap | przyciąganie |
| density (darkness) | gęstość druku, zaczernienie | dithering | rozpraszanie |
| canvas | obszar roboczy | agent / assistant | agent / asystent |
| tap (iOS) | stuknij | tap / click (Android, studio) | kliknij |
| margin (blank space) | margines | length (of a label) | długość |
| sheet (of labels, A4/Letter) | arkusz etykiet | gap (between labels on a sheet) | odstęp |
| tail (of a cable label) | ogonek | cable label | etykieta na kabel |
| contact (address book) | kontakt | vCard file | plik vCard |
| content type (2D code) | typ zawartości | network name (Wi-Fi SSID) | nazwa sieci |

Product names, units and codes (QR, EAN, BLE, RFID, PDF, CSV, MCP, mm, dpi) stay as they are.
