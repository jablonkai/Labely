# Brazilian Portuguese (`pt-BR`) style guide

Read the surrounding `pt-BR` entries first and reuse their words.

## Register and grammar

- Address the user as `você`, the convention of Android and macOS/iOS in Brazil. Prefer the
  imperative without a pronoun: `Escolha uma impressora`, `Toque em um elemento…` (mobile),
  `Clique para adicionar…`, `Selecione parte do texto…` (studio). Never use `tu` or the formal
  `o senhor`.
- Menu items, buttons and commands use the infinitive: `Anexar CSV…`, `Exportar PDF…`,
  `Localizar registro…`, `Salvar como modelo`. Panel and section titles are nouns: `Camadas`,
  `Propriedades`, `Histórico de impressões`. Keep the trailing `…` when English has it (it
  means "opens a dialog").
- Sentence case: capitalise only the first word and proper names (`Salvar como…`, not
  `Salvar Como…`). System app names keep their capitals: `Ajustes do Sistema` (macOS),
  `Ajustes` (iOS Settings app), `Configurações` (Android settings and Labely's own settings).
- Status and confirmations use the participle or a short sentence: `Salvo.`, `Impresso`,
  `Exportado.`, `Excluir modelo?`, `“%1$s” será removido da sua biblioteca.`
- Gender and number agree with the noun meant: `impressora` is feminine (`Conectada`,
  `Nenhuma impressora conectada`), `papel`, `modelo`, `registro` are masculine.
- Articles go before the product name in running text: `O Labely precisa…`,
  `Permita que o Labely use o Bluetooth`. Placeholders stay where the grammar needs them:
  `Coluna %1$s` (not `%1$s coluna`), `Cópia de %1$s`, `Restam { $left } de { $total } etiquetas`.
- Use typographic quotes `“ ”` around names, and avoid the apostrophe (Android needs `\'`).

## Plurals

CLDR `pt` has `one` (0 and 1), `many` (very large compact numbers) and `other`. List all
three; `many` has the same text as `other`:
`[one] { $count } etiqueta` / `[many] { $count } etiquetas` / `*[other] { $count } etiquetas`
(Fluent), `<item quantity="one">%1$d modelo</item>` plus `many` and `other` (Android), and the
same three in xcstrings `variations.plural` (iOS). Because `one` also covers 0, never write a
literal `1` in the `one` branch; use the placeholder. Messages that English writes without a
selector but that count things (`{ $count } records`) get a selector in `pt-BR` too, so the
noun agrees.

## Glossary

| EN | PT-BR | EN | PT-BR |
|---|---|---|---|
| label | etiqueta | template | modelo |
| printer | impressora | paper / roll | papel / rolo |
| element | elemento | record / column | registro / coluna |
| barcode | código de barras | QR / 2D code | código QR / código 2D |
| application identifier (GS1 AI) | identificador de aplicação (AI) | check digit | dígito verificador |
| print | imprimir / impressão | print history | histórico de impressões |
| serial number | número de série | attach | anexar |
| hex / letters (serial format) | hex / letras | restart (serial, per record) | reiniciar (a cada registro) |
| undo / redo | Desfazer / Refazer | select all | Selecionar tudo |
| open / save / close | Abrir / Salvar / Fechar | starter / mine | Iniciais / Meus |
| delete / remove | Excluir / Remover | search / find | Pesquisar / Localizar |
| scan (printers) | procurar | scan (code, camera) | escanear |
| layer | camada | properties | propriedades |
| bind / bound / unlink | vincular / vinculado / desvincular | spreadsheet / sheet | planilha |
| print job / queue | trabalho de impressão / fila | density, darkness | densidade |
| offset | deslocamento | mirror / mirror copy | espelhar / cópia espelhada |
| flip | virar | rotate / turn | girar |
| crop | cortar | cut (clipboard) | recortar |
| merge / split (cells) | mesclar / dividir | snap | encaixar |
| grid | grade | rulers | réguas |
| dithering / threshold | pontilhamento / limiar | grayscale | tons de cinza |
| gap labels / black mark | etiquetas com espaço / marca preta | continuous roll | rolo contínuo |
| calibrate | calibrar | lid | tampa |
| canvas | tela | engine | mecanismo |
| agent / assistant | agente / assistente | settings | Configurações |
| check (label) / finding | verificação / ocorrência | width / height (short) | L / A |
| margin (blank space) | margem | length (of a label) | comprimento |
| sheet (of labels, A4/Letter) | folha de etiquetas | gap (between labels on a sheet) | espaço |
| tail (of a cable label) | cauda | cable label | etiqueta para cabo |
| contact (address book) | contato | vCard file | arquivo vCard |
| content type (2D code) | tipo de conteúdo | network name (Wi-Fi SSID) | nome da rede |

Product names, units and codes (Labely, QR, EAN, BLE, RFID, PDF, CSV, MCP, mm, dpi, pt) stay
as they are, and so do `Bluetooth`, `Wi-Fi`, `firmware`, `hardware`, `status` and `patch
panel`, which Brazilian users know in English.
