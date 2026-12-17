# Using Labely from an agent

## The loop

1. **Discover.** Call `command_list`, or `command_list {prefix: "element."}`. Every command
   comes with its params and output JSON Schemas, a description, and its kind (`query`, `edit`,
   `device` or `ui`).
2. **Create.** Call `document_new {width_mm, height_mm, printer_model?}`. Give the printer
   model (for example `niimbot.b21_pro`) so that checks and previews use its dpi and head
   width.
3. **Build.** Send one `command_batch` that adds every element (see
   [batch-examples.md](batch-examples.md)). A batch is atomic: either all steps apply or none
   do, and it is one undo step. Save, export and print after the batch: an atomic batch
   refuses steps it cannot roll back (see [tools.md](tools.md#atomic-batches)).
4. **Look.** Call `render_preview`. It returns the exact 1-bit print raster as an `image/png`
   block, plus `width_dots`, `height_dots` and `dpi`.
5. **Check.** Call `check`, which runs `doc.check`. Fix every issue with severity `error`, and
   consider the warnings. Rule ids are listed in [tools.md](tools.md#doccheck-rules).
6. **Print.** Call `print {address, copies?, density?}`. If the printer is not connected yet,
   run `command_run {id: "device.connect", params: {address}}` first. Printing returns
   `forbidden` until the user allows it, and so does connecting to a `tcp:` address or to a
   `usb:` port that `device.scan` does not list. For long jobs pass `wait: false` and follow the
   returned `job_id` with `job.get` or `job.wait`.

Units are millimetres, angles are degrees, and font sizes are points. The origin is the top-left
corner of the label. Element ids are stable integers.

## Files

Paths must be below an allowed folder:
- **Studio:** the folders in Settings → Agents, by default `Documents/Labely` in the user's
  home. Only the user can change them.
- **Headless:** the `--root` directories, by default the current directory.

Hidden files and directories below an allowed folder (`.ssh`, `.env`, `AppData`) and Labely's
own app-data directory are always refused, also through links. Use absolute paths; a
`forbidden` error lists the allowed folders in `accepted`. If the file is elsewhere, ask the
user to move it or to add its folder. The same holds for `document_save` without a path when
the user opened the document from elsewhere. Templates, papers and the print history are reached by
name through `template.*`, `paper.*` and `job.history*`, not by path.

## Envelopes

Every tool returns the command envelope in two places: as JSON text and as
`structuredContent`.

```json
{"ok": true, "result": {...}, "changed": [3], "created": [4], "warnings": []}
{"ok": false, "error": {"code": "bad_params", "message": "...", "param": "width_mm",
                        "accepted": ["..."], "hint": "..."}}
```

Error codes are stable:

| Code | Meaning |
|---|---|
| `unknown_command` | No command has this id. `accepted` lists the nearest ids. |
| `bad_params` | The params are invalid. `param` points at the field. |
| `disabled` | The command cannot run now, for example because there is nothing to undo. |
| `no_document` | No document is open. |
| `not_found` | An id or path does not exist. `accepted` lists the valid ones. |
| `device_unavailable` | The printer is off, out of range or not connected. |
| `device_error` | The printer reported a problem. Follow the `hint`. |
| `cancelled` | The call was cancelled. In the studio this happens when the UI did not take the call within 30 s; a print it started may take longer. An atomic batch that asked a printer also reports it when the user changed its document meanwhile; nothing was changed, so repeat it. A cancelled print job also reports it. |
| `forbidden` | Blocked by policy: a path outside the allowed folders, a hidden file, Labely's own data, or printing, or connecting to an address of your own, while agent printing is off. |
| `internal` | A bug in Labely. The state is unchanged. |

Some errors also have a `reason`: a stable snake_case cause within the code. Match on it, never
on the `message` text, which may be reworded. An error without one of these causes has no
`reason` field.

| Code | Reason | Meaning |
|---|---|---|
| `bad_params` | `template_exists` | `template.save` or `template.move`: a template with that name is already there. For `template.save`, pass `overwrite: true` to replace it. |
| `bad_params` | `folder_exists` | `template.folder`: a folder with that name is already there. |
| `device_unavailable` | `bluetooth_off` | Bluetooth is switched off (reported by the mobile apps). |
| `device_unavailable` | `bluetooth_permission` | The app may not use Bluetooth (reported by the mobile apps). |
| `device_unavailable` | `not_found` | There is no device at the address. |

Envelope-level params work on every command:
- `terse: true` drops `result`.
- `coalesce: "<key>"` merges consecutive edits that use the same key into one undo step.

## References inside a batch

A step can use the result of an earlier step:
- `"$0.id"` is the `id` field of step 0's result.
- `"$last.id"` is the same field of the step before.
- `"$$"` gives a literal `$`.

The reference must be the whole string value. It is then replaced by the referenced JSON
value.

## Studio (live) mode

When the studio is running, `labely mcp` forwards to it, and the agent edits the document the
user sees.
- **Waiting.** Calls wait while the user is dragging or has a dialog open.
- **Selection.** `selection.get` returns what the user selected. Use it for requests like
  "make the selected text bold".
- **Printer steps in a batch.** The user can edit while they wait; see
  [tools.md](tools.md#batches-that-wait-for-a-printer).
- **Undo.** The user can undo agent edits. An atomic batch is one step.
- **Restart.** `labely mcp` reads the connection file before every call. When the studio
  restarted, also on another port or with a new token, the next call goes to the new studio.
  Its first result says so, in `warnings` or in the error `hint`, because the earlier
  document, selection and undo history may be gone. Call `document_get` before you continue.
- **Studio gone.** While no studio is reachable, calls return `disabled` with a hint and
  nothing is run. The bridge does not switch to headless mid-session. It connects again by
  itself once a studio runs.
- **Call cut off.** A call that was running when the studio stopped returns `cancelled`. The
  studio may or may not have applied it, and the bridge never sends a call twice. Check the
  state before you repeat it.

## Printing without MCP

A program that cannot speak MCP can print with one HTTP call to the studio, `POST /print`, or
by writing a data file into a folder that `labely watch` prints. Both are described in
[../automation.md](../automation.md). `POST /print` takes the `print.submit` params plus
`template` and `data`, answers with the same envelope, and is refused with `forbidden` until
the user allows agent printing.

## Journal and scripts

`history.journal` returns the session's successful edits as `[{id, params}]`. That list is a
script: pass it as the `steps` of a `command_batch`, or save it to a file and run
`labely run --script steps.json --save out.labely`. To record a session from the CLI, add
`--journal steps.json` to `labely run`.
