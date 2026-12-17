# ADR-0058: Operator mode: open a label for printing

- Status: proposed
- Date: 2026-12-14

## Context
Someone who only prints a finished template (a shop assistant, a family member) got the full
editor and could change the design by accident (issue #222). No frontend had a "fill in and
print" mode. The fields to fill in exist since ADR-0048: variables marked `ask_at_print` and
the job-only `variables` of `print.submit` and `render.preview`. Label LIVE has "frozen"
designs for this; a NiimBlue user asked for two-click printing.

Rejected: a property of the file (a "frozen" template). It changes the format and every
reader of it, it needs an editor to set and unset it, and it is no protection: anyone with the
file can edit it in another program. Rejected: a PIN or password on the way back to the
editor. Without accounts it guards nothing, and it would read as a security feature.

## Decision
- **How the file is opened, not the file.** Operator mode is state of the frontend: the
  studio keeps the opened-for-printing document ids in `UiState.operator`
  (`LabelyApp::open_for_printing`, `LabelyApp::operating`), Android and iOS a flag on the
  open document (`EditorState.operator` on Android, `EditorState.forPrinting` in LabelyKit).
  No format change, no new command and no FFI method (ADR-0042).
- **The operator screen is the print form.** The studio's print dialog body is
  `dialogs::print_body`, shared by the dialog and `dialogs::operator`. Android's `PrintSheet`
  content is `PrintForm(ed, operator)`, shared with `OperatorScreen`; iOS's `PrintSheet` takes
  `forPrinting` and `OperatorScreen` hosts it. It shows the fields of the asked variables, the
  preview drawn with what is typed, record paging and the records and copies-column choices
  when the label has data, the count and copies, the printer and its status, the print
  options and Print. A label that asks for nothing says so ("This label has nothing to fill
  in"). The dialog's Cancel is left out; a queued job leaves the screen as it is for the next.
- **Nothing edits the document.** The studio shows no toolbar, rail, layers, inspector or
  canvas; the menu bar is only File with New, Open, Templates, Close, "Open for printing…" and
  "Edit template…"; only the home shortcuts act (`menu::shortcuts`), so undo, redo, save and
  delete do not. The phones show no canvas, inspector, undo, redo or document menu. The typed
  values are job parameters as in ADR-0048: the document is not dirty, the phones' save after
  every edit does not run, and the file is unchanged. With several labels open, the studio
  keeps the typed values per label. Agents over MCP can still edit it.
  The label stays locked behind the studio's home tab (`LabelyApp::locked`): the menus act on a
  label only while the editor is in front (`LabelyApp::can_edit_active`), a dropped or opened
  PDF is refused, and a detected roll (ADR-0041) or the paper library does not change it.
- **The way out asks.** "Edit template…" opens a confirmation that says it guards against
  accidental changes and is not a lock; then the full editor shows the same document and the
  typed values are dropped.
- **Entry points.**
  - *Studio:* File → "Open for printing…", "Open for printing" in the context menu of a
    recent file on the home screen, and `labely-studio --print-mode FILE`
    (`StudioOptions.print_mode`).
  - *Android and iOS:* "Open for printing" in the menu of a label on the home list.
  - *CLI:* nothing new. `labely print FILE --var NAME=VALUE` already prints without editing
    (ADR-0048).
- **Not done.** A `labely://` link does not open in operator mode: the link handlers open a
  new unsaved document and have no place to say how. The choice is not remembered per file.
  There is no serial-start field: `print.submit` has no such job parameter, and this issue
  adds none.

## Consequences
- No command schema changed, so `API_VERSION` stays 3 and the schema hash is unchanged.
- `design/labely-mobile.figcraft` has no operator screen; the phones reuse the editor's top bar
  and the print sheet's styles.
- Tests: studio `print_mode_fills_in_and_prints_without_editing`,
  `operator_screen_leaves_for_the_editor_after_asking`,
  `home_tab_menus_leave_the_hidden_document_alone`,
  `a_label_opened_for_printing_takes_no_files_or_pastes` and
  `detected_paper_leaves_a_label_opened_for_printing_alone` (`crates/studio/tests/ui.rs`), Android
  `EditorStateTest.openForPrintingPrintsWithoutEditing`, LabelyKit
  `FeatureTests.openForPrintingPrintsWithoutEditing`. The studio's argument parsing has no
  test; the test opens with `StudioOptions.print_mode`, which `--print-mode` sets.
- *Unverified* on a phone: the operator screens ran only in unit tests on the host and an iOS
  simulator build.
