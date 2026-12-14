# French (`fr`) style guide

French as used in France. Read the surrounding `fr` entries first and reuse their words.

## Register and grammar

- Address the user formally (vous), as macOS, iOS and Android do in French: `Choisissez un
  modèle`, `Touchez un élément…` (mobile), `Cliquez pour ajouter…`, `Faites glisser…` (studio).
- Menu items, buttons and action labels are infinitives: `Ouvrir…`, `Enregistrer comme
  modèle…`, `Joindre un fichier CSV…`, `Rechercher un enregistrement…`. Panel titles and
  property names are nouns: `Calques`, `Propriétés`, `Rayon des angles`. Keep the trailing `…`
  when English has it (it means "opens a dialog").
- Hints and instructions are full sentences in the imperative with vous: `Connectez d’abord une
  imprimante.` Status messages use the past participle: `Enregistré.`, `Calibrage terminé.`
- No English-style title case; capitalise only the first word (and proper names). App
  Intents titles too: `Imprimer une étiquette`, not `Imprimer Une Étiquette`.
- Typography: a no-break space (U+00A0) before `:` and inside `« »`, and a narrow no-break
  space (U+202F) before `;`, `?` and `!`. Quotes are `« … »`, the apostrophe is `’`
  (never ASCII `'`, which Android would need to escape). `%` takes a no-break space in running
  text (`Batterie 80 %`), except in compact code strings such as `L 7%, M 15%`.
- Agreement follows the noun: `étiquette` and `imprimante` are feminine
  (`Connectée`, `« %@ » enregistrée`), `modèle`, `papier`, `élément` are masculine. Where the
  noun is unknown, use the masculine or `sélectionné(s)`.
- Settings: `Réglages` on macOS and iOS (studio, iOS), `Paramètres` on Android, matching each
  system.

## Plurals

CLDR categories for French are `one`, `many` and `other`. `one` covers 0 and 1 (`0 étiquette`,
`1 étiquette`); `many` is only for very large numbers in compact notation, so it always has
the same text as `other`. Every Fluent selector lists `[one]`, `[many]` and `*[other]`, every
Android `<plurals>` and xcstrings `variations.plural` lists `one`, `many` and `other`.
Because `one` also matches 0, never hard-code `1` in a `one` branch: write
`[one] { $count } tâche d’impression`, not `[one] 1 tâche d’impression`.

## Glossary

| EN | FR | EN | FR |
|---|---|---|---|
| label | étiquette | template | modèle |
| printer | imprimante | paper / roll | papier / rouleau |
| element | élément | record / column | enregistrement / colonne |
| barcode | code-barres | QR / 2D code | code QR / code 2D |
| application identifier (GS1 AI) | identifiant d’application (AI) | check digit | chiffre de contrôle |
| print | impression; Imprimer (action) | print history | historique d’impression |
| serial number | numéro de série (N° de série) | attach | joindre |
| hex / letters (serial format) | Hexa / lettres | restart (serial, per record) | recommencer (à chaque enregistrement) |
| undo / redo | Annuler / Rétablir | select all | Tout sélectionner |
| open / save / close | Ouvrir / Enregistrer / Fermer | starter / mine | De base / Les miens |
| starter templates | modèles de base | my templates | mes modèles |
| bind / bound | lier / lié | link (paper to roll) | associer |
| layer | calque | print job / queue | tâche d’impression / file d’impression |
| settings | Réglages (macOS, iOS) / Paramètres (Android) | snap / snapping | aimanter / magnétisme |
| density (darkness) | densité / intensité | dithering | tramage |
| calibrate | calibrer / calibrage | RFID tag | puce RFID |
| lid | capot | finding (check) | constat |
| spreadsheet | feuille de calcul | canvas | canevas |
| margin (blank space) | marge | length (of a label) | longueur |
| sheet (of labels, A4/Letter) | planche d’étiquettes | gap (between labels on a sheet) | espace |
| tail (of a cable label) | queue | cable label | étiquette de câble |
| contact (address book) | contact | vCard file | fichier vCard |
| content type (2D code) | type de contenu | network name (Wi-Fi SSID) | nom du réseau |

Product names, units and codes (QR, EAN, BLE, RFID, PDF, CSV, mm, dpi) stay as they are.
