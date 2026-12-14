# Spanish (`es`) style guide

Neutral Spanish as used in Spain, written so Latin American readers find it natural too. Read
the surrounding `es` entries first and reuse their words.

## Register and grammar

- Address the user informally (tú), as Apple and Google do in Spanish: `Elige una impresora`,
  `Toca un elemento…` (mobile), `Haz clic…`, `Selecciona…` (studio). Never mix in `usted`.
- Menu items, buttons and commands are infinitives: `Abrir…`, `Guardar como plantilla…`,
  `Exportar PDF…`, `Adjuntar CSV…`, `Buscar registro…`. Section titles and panel names are
  nouns: `Capas`, `Propiedades`, `Historial de impresión`. Keep the trailing `…` when English
  has it (it means "opens a dialog").
- Sentence case: capitalise only the first word and proper names (`Ajustes del Sistema` is a
  macOS name). No English-style title case.
- Questions and exclamations open with `¿` and `¡`: `¿Eliminar la plantilla?`, `¡Hola!`.
- Agreement follows the noun: `etiqueta`, `plantilla`, `impresora`, `columna`, `capa` are
  feminine (`guardada`, `conectada`); `elemento`, `registro`, `papel`, `rollo`, `código` are
  masculine (`seleccionado`, `vinculado`). Status words without a noun use the masculine
  (`Guardado`, `Impreso`).
- Placeholders stay intact and get a natural article or preposition around them:
  `Imprimir registro { $record }`, `Columna %1$s`, `Conectado: { $name }`.
- Never change numbers that come from placeholders. Units keep a space (`50 mm`, `203 dpi`);
  percentages stay attached as in English (`{ $percent }%`, `15%`), so format strings match.

## Plurals

Spanish uses the CLDR categories `one`, `many` and `other`. `many` covers large round numbers
(a million and above, "de millones"); in UI text it reads exactly like `other`, so give `many`
the same text as `other`. Every Fluent number selector lists `[one]`, `[many]` and `*[other]`;
every Android `<plurals>` has `one`, `many` and `other` items; every xcstrings
`variations.plural` has `one`, `many` and `other`. A number is followed by a plural noun from 2
on and for 0: `0 etiquetas`, `1 etiqueta`, `5 etiquetas`. Where English has a plain string with
a count (no selector), keep it plain and use the plural noun.

## Glossary

| EN | ES | EN | ES |
|---|---|---|---|
| label | etiqueta | template | plantilla |
| printer | impresora | paper / roll | papel / rollo |
| element | elemento | record / column | registro / columna |
| barcode | código de barras | QR / 2D code | código QR / 2D |
| application identifier (GS1 AI) | identificador de aplicación (IA) | check digit | dígito de control |
| print | imprimir (verb), impresión (noun) | print history | historial de impresión |
| serial number | número de serie | attach | adjuntar |
| hex / letters (serial format) | Hex / letras | restart (serial, per record) | reiniciar (en cada registro) |
| undo / redo | Deshacer / Rehacer | select all | Seleccionar todo |
| open / save / close | Abrir / Guardar / Cerrar | starter / mine | Predefinidas / Mías |
| layer | capa | properties | propiedades |
| bind / bound | vincular / vinculado | link (paper to roll) | vincular |
| print job / queue | trabajo de impresión / cola | density / darkness | densidad / intensidad |
| grid / snap | cuadrícula / ajustar | offset | desplazamiento |
| mirror / flip | espejo, copia reflejada / voltear | dithering / threshold | tramado / umbral |
| settings | ajustes | appearance | aspecto |
| font | fuente | border (element) | marco |
| delete / remove / clear | eliminar / quitar / borrar | spreadsheet / sheet | hoja de cálculo / hoja |
| agent / assistant | agente / asistente | lid / battery | tapa / batería |
| margin (blank space) | margen | length (of a label) | longitud |
| sheet (of labels, A4/Letter) | hoja de etiquetas | gap (between labels on a sheet) | separación |
| tail (of a cable label) | cola | cable label | etiqueta para cable |
| contact (address book) | contacto | vCard file | archivo vCard |
| content type (2D code) | tipo de contenido | network name (Wi-Fi SSID) | nombre de red |

Product names, units and codes (Labely, Bluetooth, Wi-Fi, QR, EAN, BLE, RFID, PDF, PNG, CSV,
MCP, USB, mm, dpi, pt) stay as they are, and so do keyboard shortcuts and command ids.
