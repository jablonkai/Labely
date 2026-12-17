# ADR-0012: Session policy for file roots and print gating

- Status: proposed
- Date: 2026-11-14

## Context
ADR-0005 limits agents to configured file roots and keeps printing off until the user allows
it. If the MCP layer checked tool arguments, steps inside `command.batch`, `$N` references
and new file-taking commands could slip past it.

## Decision
- **Where.** `labely_core::Policy {file_roots, allow_print}` lives on the `Session`.
  `Session::execute` refuses `print.*` when printing is off, so the check also covers batch
  steps. Update (#114): the gate reads the command's `CommandMeta::needs_print` flag
  (`print.submit`, `device.calibrate`), not its id. File commands resolve paths through `Ctx::check_path`. These are `doc.open`,
  `doc.save`, `element.add_image`, and `device.connect` with `fake:<dir>`, because a
  FakePrinter writes files.
- **Error.** The new error code is `forbidden`, with the roots in `accepted` and a hint.
- **Defaults.** The CLI is unrestricted. `labely mcp --headless` restricts to `--root` dirs
  (default: the current directory) and prints only with `--allow-print`. The studio runs agent
  calls under a restricted policy: the folders below, and printing only while
  "Allow agents to print" is ticked. User actions keep the unrestricted policy.
- **Studio folders.** Update (#265): the default was the whole home directory, which let any
  MCP client read keys and overwrite shell start-up files. It is now `Documents/Labely` in the
  home directory, created at the first agent call (not at start, as macOS asks the user before
  an app may use `Documents`). The user adds and removes folders in Settings → Agents; they are
  kept in `studio.json` and apply at once, also to `POST /print`. `--agent-root` replaces them
  for one run and makes the list read-only. No command changes the list.
- **Refused below a root.** Update (#265): `Policy::agent` also refuses, on the resolved path,
  - Labely's app-data directory (connection token, preferences, recovery copies, history),
    even when a root is that directory or lies inside it;
  - files and directories below a root that are hidden, by a leading dot or by the Windows or
    macOS hidden flag (`AppData`, `~/Library`). What is above the root does not count, so a
    hidden directory can be used by making it a root.

  The studio's agent calls, `POST /print` and headless `labely mcp` use it: an agent gets the
  same answer on either route, and the headless default root, the current directory, can be
  the home directory. `labely watch` and the mobile engine keep `Policy::restricted`: the user
  drives them, and the mobile root is the app-data directory itself. Templates, papers and
  history are addressed by name, not by path, and stay available.
- **Paths.** Paths are canonicalised; `..` cannot escape a root. Update (#245): for a path that
  does not exist yet, every existing part is canonicalised, and writing through a symlink whose
  target does not exist is refused. `check_path` returns the resolved path, which is the one to
  read or write; results and documents keep the path as it was given.
- **Connecting.** Update (#246): `device.connect` is the only command that opens a connection, and
  it asks `Policy::check_connect` first. While printing is off it accepts only printers that
  Labely finds itself (`ble:`, `sim:`, a `usb:` port that is plugged in) and addresses that are
  already connected. `tcp:`, any other `usb:` path and unknown schemes are `forbidden` before
  anything is opened, so an agent cannot scan the network or open device files. With printing
  allowed, every address works. `fake:<dir>` follows the file roots in both cases.
- **Bounded reads.** Update (#267): file commands read through a size limit (a document file:
  256 MiB, which `doc.save` also refuses to exceed) and refuse anything that is not a regular
  file, such as a named pipe, which could block or never end. Update (#346): the opened file is
  checked again, so one swapped in after the first check is refused too. Update (#348): a
  document whose values would take more than about 1 GiB of memory is refused before it is
  parsed, and `doc.save` refuses to write one.

## Consequences
- Update (#215, #282): `labely watch` is the one CLI command that restricts itself, to its
  `processing` folder and the template file, and `POST /print` jobs run under the agent policy
  (ADR-0051).
- Every new command that touches files must call `check_path`; review checks this.
- The policy is not saved in documents or the journal.
