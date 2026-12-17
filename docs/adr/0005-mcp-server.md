# ADR-0005: MCP server design

- Status: proposed
- Date: 2026-11-14

## Decision
- **Crate.** `rmcp` 3.10 (official SDK; MCP spec 2026-07-28) in `labely-mcp`, using the features
  `transport-io`, `transport-streamable-http-server` and `macros`.
- **Studio server.** Streamable HTTP on `127.0.0.1:7878/mcp`.
  - Loopback bind only. Rejects requests whose `Origin` or `Host` is not local.
  - Requires a bearer token from `<app-data>/mcp-connection.json` (mode 0600).
  - The user can turn it off.
- **`labely mcp` (stdio).** Bridges to the running studio. Without one it runs a headless
  in-process Session (`--headless` / `--connect` force either mode).
  - The mode is chosen at start. A bridge reads the connection file before every call and
    reconnects once per call when its studio is gone. It never falls back to headless
    mid-session and never sends a call twice: failures are `{ok: false}` envelopes with a hint.
- **Tools.**
  - Generic: `command_list`, `command_run`, `command_batch`.
  - Curated: `document_get`, `document_new`, `document_open`, `document_save`, `render_preview`
    (PNG of the actual print raster, plus dots and dpi), `check`, `device_list`, `device_status`,
    `print`, `undo`, `redo`.
  - Hints: `readOnlyHint` and `destructiveHint` come from `CommandMeta.kind`, with two
    exceptions: a device command that only reads (`read_only`) is read-only, and a command
    that writes a file (`has_side_effects`) is destructive and never read-only (#173).
- **Safety.**
  - Agents cannot print until the user allows it in the studio, or in headless mode with
    `--allow-print`.
  - File access is limited to the configured read and write roots.
- **Threading.** Studio calls reach the UI thread through a channel with a deadline. They are
  deferred during gestures and dialogs. Update (#261): a command that waits for a printer or
  the print queue (`CommandMeta::detached`) only starts there. It runs on the thread of the
  call, on a detached copy of the session under the agent policy of that moment, with no
  deadline. Update (#342): a `command.batch` with such steps does not hold the UI thread (or
  the lock of `execute_shared`) either.
  - Non-atomic: each step is a call of its own. It promised no more than that, and a step that
    printed or connected is never run twice because of an edit elsewhere.
  - Atomic: it runs on a detached copy, and the UI thread takes the result over in one go
    (`Session::adopt_batch`). When the user edited or closed a document it touched, it fails
    with `cancelled` and changes nothing. Its printer steps only read, so a repeat is safe.
  - Refusing these steps in a batch was rejected: atomic batches use `paper.detect` and
    `device.status` results in later steps (#172).

## Consequences
- Update (#215): the studio's listener also serves `POST /print` behind the same guard
  (ADR-0051).
- Update (#283): `Origin` and `Host` are parsed strictly as a loopback host (`localhost`,
  `127.0.0.1`, `[::1]`, any letter case) with an optional port. Every `Origin` header must
  pass, and `null` is refused. The host is the `Host` header and, when the request target
  carries one, its authority: both must be loopback (403), and no host or more than one `Host`
  header is a 400. rmcp has its own `Host` check on `/mcp` with the same hosts; the guard
  runs first and is stricter, so its rule holds on every route.
- One tool per command was rejected because it creates too many tools for clients.
  `command_list` exposes the full schemas instead.
- UNCERTAIN: rmcp may only reply over SSE instead of plain JSON. Clients cope either way. The
  fallback is a JSON-only endpoint behind the same handler.
