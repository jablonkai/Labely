# Russian (`ru`) style guide

Read the surrounding `ru` entries first and reuse their words.

## Register and grammar

- Address the user formally with a lowercase «вы», as macOS, iOS and Android do in Russian:
  `Выберите принтер`, `Нажмите на элемент…` (mobile), `Щёлкните…`, `Перетащите…` (studio).
  Never «ты», never a capitalised «Вы».
- Menu items, buttons and actions are infinitives: `Открыть…`, `Сохранить как шаблон…`,
  `Прикрепить CSV…`, `Напечатать`, `Найти запись…`. Panel, section and field labels are nouns:
  `Слои`, `Свойства`, `Экспорт в PDF…`, `Межстрочный интервал`. Status messages use short
  participles: `Сохранено.`, `Экспортировано.`, `Калибровка завершена.` Keep the trailing `…`
  when English has it (it means "opens a dialog").
- Cancel is `Отмена` on buttons; `Отменить` is Undo (and `Отменить печать`).
- No English-style title case; capitalise only the first word and proper names. This applies
  to App Intents titles too: `Напечатать этикетку`, not `Напечатать Этикетку`.
- Write `ё` (`ещё`, `чёрный`, `подключён`), as Apple and Google do in Russian.
- Quotes are «ёлочки»: `Сохранить изменения в «{ $name }» перед закрытием?`. Use the em dash
  with spaces as a copula: `Первая строка — заголовок`.
- Adjectives and participles agree with the noun they describe: `этикетка` (f), `шаблон` (m),
  `бумага` (f), `элемент` (m). When the noun behind a placeholder is unknown or would need a
  case ending, restructure: `Подключено: { $name }`, `Столбец %1$s`, not `%1$s столбец`.
- A count in running text that would need agreement goes after a colon, so no plural branch
  is needed: `Записей: { $count }`, `Выбрано: { $count }`, `Осталось этикеток: { $left } из { $total }`.

## Plurals

Russian needs the CLDR categories `one`, `few`, `many` and `other` everywhere English has
`one`/`other`:

| Category | Numbers | Example |
|---|---|---|
| `one` | 1, 21, 31, 101… | `{ $count } этикетка` |
| `few` | 2–4, 22–24… | `{ $count } этикетки` |
| `many` | 0, 5–20, 25–30… | `{ $count } этикеток` |
| `other` | fractions (1,5) | `{ $count } этикетки` (genitive singular, as `few`) |

- `one` also covers 21, 31…, so it must show the number: never a literal `1` (`1 label`
  in English becomes `{ $count } этикетка`, `%1$d этикетка`, `%1$lld этикетка`).
- Mind the case after a verb: `Напечатать { $count } этикетку / этикетки / этикеток`.
- Fluent: list all four with `*[other]` as default. Android `<plurals>` and xcstrings
  `variations.plural` list `one`, `few`, `many`, `other`.

## Glossary

| EN | RU | EN | RU |
|---|---|---|---|
| label | этикетка | template | шаблон |
| printer | принтер | paper / roll | бумага / рулон |
| element | элемент | record / column | запись / столбец |
| barcode | штрихкод | QR / 2D code | QR-код / 2D-код |
| application identifier (GS1 AI) | идентификатор применения (AI) | check digit | контрольная цифра |
| print (verb / noun) | напечатать / печать | print history | история печати |
| print job / queue | задание печати / очередь печати | copies | копии |
| serial number (counter) | порядковый номер | serial number (device S/N) | серийный номер, `S/N` |
| hex / letters (serial format) | шестнадцатеричные / буквы | restart (serial, per record) | начинать заново (для каждой записи) |
| attach / bind / link | прикрепить / связать / связать | unlink | отвязать |
| undo / redo | Отменить / Повторить | select all | Выбрать все |
| open / save / close | Открыть / Сохранить / Закрыть | starter / mine | Готовые / Мои |
| layer | слой | canvas | холст |
| density / darkness | плотность | dithering / threshold | дизеринг / порог |
| gap labels / black mark / continuous | этикетки с зазором / чёрная метка / непрерывная лента | calibrate | откалибровать, калибровка |
| grayscale | оттенки серого | mirror (print) / mirror copy | зеркально / зеркальная копия |
| snap / grid / guides | привязка / сетка / направляющие | crop | обрезка |
| agent (MCP) | агент | assistant (Gemini, Siri) | ассистент |
| battery | батарея | firmware | прошивка |
| spreadsheet | таблица | sheet | лист |
| settings / appearance | настройки / оформление | scan (printers / codes) | искать, поиск / сканировать |
| margin (blank space) | отступ | length (of a label) | длина |
| sheet (of labels, A4/Letter) | лист этикеток | gap (between labels on a sheet) | зазор |
| tail (of a cable label) | хвост | cable label | кабельная этикетка |
| contact (address book) | контакт | vCard file | файл vCard |
| content type (2D code) | тип содержимого | network name (Wi-Fi SSID) | имя сети |

Product names, units and codes (Labely, Bluetooth, Wi-Fi, QR, EAN, BLE, RFID, PDF, CSV, PNG,
MCP, mm, pt, dpi, MB) stay as they are, as do keyboard keys (Enter, Shift) and command ids.
