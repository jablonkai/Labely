# ADR-0004: Command registry, envelope, snapshot undo, atomic batch

- Status: proposed
- Date: 2026-11-14

## Context
The GUI, CLI, MCP and mobile apps must all share one way to change a document, and agents need
atomic multi-step edits. See prior-art.md §3–4.

## Decision
- **Command trait.** Typed `Params`/`Output` (serde + schemars 1.x, `deny_unknown_fields`) and
  `CommandMeta {label, menu, shortcut, kind, undoable, journal}`.
- **Registration.** An explicit registry list. No `inventory`, so the registry is safe for static
  and FFI linking.
- **Ids.** `area.verb_object`. Params are snake_case with units in the name (`x_mm`).
- **Single entry point.** `Session::execute(id, Value) -> Envelope`.
  - Success: `{ok, result, changed, created, warnings}`.
  - Failure: `{ok:false, error:{code, message, param, accepted, hint}}`.
  - Error codes are a stable snake_case set.
  - Update (#174): an error can also have a `reason`, a stable snake_case cause within its
    code, so that no frontend matches on the message text. The field is optional and left
    out when absent, and the codes are unchanged. The set is `command::Reason`:
    `template_exists` and `folder_exists` (`bad_params`), and `bluetooth_off`,
    `bluetooth_permission` and `not_found` (`device_unavailable`). The Bluetooth reasons
    come from the shell: `BleError` has `PoweredOff` and `PermissionDenied` next to
    `Unavailable`, carried through `TransportError` and `DeviceError::UnavailableFor`.
    `EngineError::Command` of the FFI has the `reason` too. A `doc.check` issue has an
    optional `detail` with the cause on its own; `encode_failed` sets it to the encoder's
    reason.
- **Versioning.** `API_VERSION` plus a schema-hash test.
- **Undo.**
  - Whole-document `Arc` snapshots, one per Edit command. Capped at 200 steps or a byte budget.
  - `coalesce` keys merge repeated edits such as slider drags.
  - Canvas gestures use begin/preview/commit.
  - A panic guard rolls back.
  - Rejected: inverse ops. Labels are tiny, so they add bugs without a benefit. Also rejected:
    per-frame diffing, because it bypasses commands.
- **Batch.** `command.batch` is atomic by default.
  - All step params are validated first, then the steps run, and any failure rolls back.
  - A successful batch is one undo step.
  - References: `$N.path`, `$last.path`, `$$` as escape.
  - Limits: 128 steps, 4 MiB of results.
  - Steps that cannot be rolled back are refused inside an atomic batch: device commands
    (`print.*`, `device.*`, `job.*` queue control, `paper.detect`), file and library writes
    (`doc.save`, `export.*`, and the `template.*`, `paper.*` and `job.history_*` writes),
    `doc.open`, `doc.close`, `history.*` and nested batches.
  - Update (#114): each command declares this on its `CommandMeta` with the capability
    flags `touches_device` (set by the `device` kind), `has_side_effects` and `standalone`;
    `CommandMeta::refused_in_atomic` is their union. No id or prefix list is matched. The
    flags `needs_print` (ADR-0012) and `detached` (ADR-0019) work the same way, and the
    test `capability_flags_are_pinned` pins every command's flags.
  - Update (#172): a device command that only reads declares `read_only` and is allowed
    inside an atomic batch, because a rollback has nothing to take back:
    `device.list`, `device.models`, `device.status`, `device.settings` and `paper.detect`.
    `refused_in_atomic` is now `(touches_device && !read_only) || has_side_effects ||
    standalone`. The three that ask the printer can fail with `device_unavailable`, which
    rolls the batch back like any failing step. `device.scan` is `detached` and stays
    refused. The MCP tool annotations follow the same flag: a read-only device tool has
    `readOnlyHint: true` and `destructiveHint: false`.
- **Journal.** Journal entries `{id, params}` give CLI scripts and replay tests.

## Consequences
- Menus, shortcuts and MCP tool listings are generated from metadata.
- Every new feature starts with a command and a schema.
