# Italian (`it`) style guide

Read the surrounding `it` entries first and reuse their words.

## Register and grammar

- Address the user informally (tu), as Apple and Google do in Italian: `Scegli una stampante`,
  `Tocca un elemento…` (mobile), `Fai clic…`, `Seleziona…` (studio).
- Menu items and buttons are imperatives (tu), like the system menus: `Apri…`, `Salva come
  modello…`, `Allega CSV…`, `Trova record…`. Panel titles and settings are nouns: `Livelli`,
  `Proprietà`, `Cronologia di stampa`. Keep the trailing `…` when English has it (it means
  "opens a dialog").
- Confirmation titles use the infinitive question: `Eliminare il modello?`,
  `Cancellare la cronologia?`.
- No English-style title case; capitalise only the first word (and proper names).
- Use the typographic apostrophe `’` (`l’etichetta`, `un’etichetta`), never `'`, and the
  curly quotes `“…”` as in English.
- Agree adjectives and past participles with the noun: `stampante` is feminine
  (`Connessa`, `Nessuna stampante trovata`), `etichetta` is feminine (`Stampata`), `modello`
  and `elemento` are masculine. Standalone status words with no clear noun use the masculine
  (`Salvato`, `Esportato`).
- Placeholders stand alone; avoid putting an article that must agree with an unknown value
  right before them (`Colonna %1$s`, not `la %1$s colonna`).

## Plurals

CLDR categories for Italian are `one`, `many` and `other`. `many` is only used for very large
round numbers (e.g. 1 000 000 "di"), so it has the same text as `other`. Every Fluent number
selector, Android `<plurals>` and xcstrings `variations.plural` lists all three, with
`*[other]` as the Fluent default: `[one] { $count } etichetta`, `[many]`/`*[other]
{ $count } etichette`. `record` and `file` are invariable (`3 record`, `2 file`).

## Glossary

| EN | IT | EN | IT |
|---|---|---|---|
| label | etichetta | template | modello |
| printer | stampante | paper / roll | carta / rotolo |
| element | elemento | record / column | record / colonna |
| barcode | codice a barre | QR / 2D code | codice QR / 2D |
| application identifier (GS1 AI) | identificatore di applicazione (AI) | check digit | cifra di controllo |
| print | stampa (noun), Stampa (button) | print history | cronologia di stampa |
| serial number | numero di serie | attach | allega |
| hex / letters (serial format) | esadecimale / lettere | restart (serial, per record) | ricomincia (a ogni record) |
| undo / redo | Annulla / Ripeti | select all | Seleziona tutto |
| open / save / close | Apri / Salva / Chiudi | starter / mine | Predefiniti / Miei |
| layer | livello | canvas | area di lavoro |
| bind / unlink | collega / scollega | density (darkness) | intensità |
| gap labels / black mark | etichette con interspazio / tacca nera | continuous roll | rotolo continuo |
| offset / mirror / turn | scostamento / specchia / ruota | dithering / threshold | retinatura / soglia |
| print job / queue | lavoro di stampa / coda | finding (check) | segnalazione |
| snap / grid | aggancio / griglia | border (element) | cornice |
| agent (MCP) / assistant | agente / assistente | lid | coperchio |
| margin (blank space) | margine | length (of a label) | lunghezza |
| sheet (of labels, A4/Letter) | foglio di etichette | gap (between labels on a sheet) | spazio |
| tail (of a cable label) | coda | cable label | etichetta per cavi |
| contact (address book) | contatto | vCard file | file vCard |
| content type (2D code) | tipo di contenuto | network name (Wi-Fi SSID) | nome rete |

Product names, units and codes (QR, EAN, BLE, RFID, PDF, CSV, mm, dpi, MCP) stay as they
are.
