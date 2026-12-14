# ADR-0048: Variables asked at print time

- Status: proposed
- Date: 2026-12-14

## Context
A label with `{{name}}` variables was filled by editing the document: `variable.set`, then
print (issue #212). A reusable template with one changing field therefore dirtied the document
on every print, put each value into the undo history and, after a save, into the file. The
print dialogs had no field for a value, and `labely print` and `labely export` could not take
one; the only route was `labely run --cmd variable.set`.

Rejected: a `variables` map whose values are objects (`{value, ask}`). It changes the shape of
an existing field, so every file with a variable and both mobile shells' `doc.get` readers
would have to change. Rejected: a session-level "job values" state set by a command. It is
state outside the document that a later print would pick up without being told.

## Decision
- **A flag beside the variables.** `Document.ask_at_print` maps a variable name to a
  `PrintPrompt {label}` (`crates/core/src/document.rs`). It is optional and left out when
  empty, so a document that asks for nothing is saved byte for byte as before, and files from
  before the flag load unchanged. `FORMAT_VERSION` stays 2, as for the optional fields added
  since ADR-0014.
- **`variable.set` sets it.** `ask_at_print` (bool) marks or unmarks the variable and `prompt`
  is the label of its field; both keep their state when absent. A `prompt` for a variable
  that is not asked for is `bad_params`. The variable's value is the default of the field.
  `Document::asked_variables` gives the fields in name order.
- **Values are job parameters.** `print.submit`, `export.png`, `export.pdf` and
  `render.preview` take `variables: {name: value}`. `commands::job_doc` lays them over the
  document's variables in a copy that only the job renders; the open document, its undo
  history, the journal and the file are not touched. Since the job owns that copy, the
  renderer's fallback to `doc.variables`, the `now` clock and a retried job all see the same
  values. The order of ADR-0014 holds: data columns, then serials, then variables. A name
  that is no variable and that no element uses is a warning, not an error.
  `commands::binding_values_with` gives the same values to a frontend that renders its own
  preview (the studio).
- **Check.** `doc.check` does not report `binding_empty` for an empty variable that is asked
  for: its value comes from the form.
- **Studio.** The print dialog lists the asked variables above the preview
  (`dialogs::asked_fields`). `PrintForm.variables` holds what was typed; the print raster is
  rendered with it while the dialog is open, and `print.submit` gets it as `variables`. The
  form starts from the document's values each time the dialog opens.
- **Android and iOS.** The print sheets show the same fields before the preview.
  `EditorState.answers` holds them, `render.preview {variables}` draws the preview and
  `PrintOptions.variables` goes to `print.submit`. The answers are dropped when the sheet
  closes, and the canvas shows the document's values again. No FFI method changed
  (ADR-0042).
- **CLI.** `labely print` and `labely export` take `--var NAME=VALUE`, repeatable; a later
  flag for the same name wins. Any variable can be given, asked for or not.
- **MCP.** Nothing to add: `command_run` and the `print` and `render_preview` tools pass
  `variables` through.

## Consequences
- The command schemas changed (`variable.set`, `print.submit`, `export.png`, `export.pdf`,
  `render.preview`, and the document in `doc.get`). `API_VERSION` stays 3: there is no release
  tag yet, and the hash pinned in `crates/core/tests/it/schema.rs` is updated.
- A Labely from before this change refuses a file that has `ask_at_print` with a parse error
  for an unknown field, not with the "upgrade Labely" message of a newer `format_version`.
- No frontend has an editor for variables, so the flag is set with `variable.set` (an agent,
  `labely run`, a batch) and not from a menu. The studio's export dialog and the mobile export
  sheets do not ask for the values; `export.*` takes them from the CLI and from agents.
- The mobile fields are not in `design/labely-mobile.figcraft`; they reuse the sheet's text
  field and caption styles.
- The print history keeps the document a job printed (ADR-0019), which is the job's copy: a
  label opened from the history has the typed values as its variables. The user's own file
  does not.
- *Unverified* on a phone: the mobile sheets ran only in unit tests on the host.
