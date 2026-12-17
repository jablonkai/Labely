# ADR-0051: Watch folder and local HTTP print endpoint

- Status: proposed
- Date: 2026-12-14

## Context
Automation needed the CLI or an MCP client (issue #215). A shop or warehouse system that can
only write a file or call a URL could not print. `labely print --data` already prints a
template with a data file; the studio's HTTP server (`crates/mcp/src/http.rs`) served only
`/mcp`.

The risks the issue names: a file that is still being written, the path policy (ADR-0012), and
a wider local attack surface.

Rejected: a file-watcher crate (`notify`). Its events differ per platform, do not arrive on
network shares, and do not say when a writer has finished, so the settle check is needed
anyway; polling a folder once a second costs nothing. Rejected: printing a file where it lies
and moving it afterwards. A move that fails after the print would print the file again on the
next poll. Rejected: a second server or port for printing, and a token of its own; one
guarded listener is less to get wrong. Rejected: `POST /print` running `doc.open` on the
studio's session, as an agent does. Every job would open a tab in front of the user.

## Decision
- **`labely watch DIR --template T -p ADDR`** (`crates/cli/src/watch.rs`). Every `.csv`,
  `.tsv`, `.xlsx`, `.xlsm`, `.xls` and `.ods` file directly in `DIR` is printed with the
  template, one label per row, and moved to `DIR/done` or `DIR/failed`. It takes the print
  options of `labely print` (`--copies`, `--copies-column`, `--density`, `--cut`, `--var`, the
  offsets, mirror, rotation, grayscale; one `JobOpts` in `main.rs`), `--interval-ms`
  (default 1000) and `--settle-ms` (default 2000).
- **Polling.** No watcher dependency. Subfolders are not looked into, so `done`, `failed` and
  `processing` are not watched. Hidden and temporary names (`.x`, `~$x`, `x~`), other
  extensions (`.part`, `.tmp`), links and folders are left alone.
- **A file is taken when it has settled.** It is not empty, and the watcher has seen its size
  and modification time unchanged for `--settle-ms`, by its own monotonic clock. The age of
  the modification time is not used: on a share whose clock is behind, a file still being
  written looks old. `--once` has one look, so it goes by the modification time alone and
  leaves a younger file where it is. The claim is a rename into
  `DIR/processing`; on Windows it fails while a writer holds the file, and the file is tried
  again on the next poll. The safe way to deliver a file is a temporary name and a rename.
- **Printed at most once.** The file is in `processing` before `print.submit` runs, and goes
  from there to `done` or `failed`. A name that is taken gets a number (`orders-2.csv`);
  nothing is overwritten: the move is a hard link, which fails on a taken name, then a remove,
  with a rename as the fallback where links are not supported. If the last move fails, the
  file stays in `processing`. Files found in `processing` at start are from a killed watcher
  and may be partly printed: they go to `failed` with a note, not to the printer.
- **One watcher per folder.** The watcher holds an exclusive lock (`File::try_lock`) on
  `DIR/.labely-watch.lock` while it runs; a second one, also a `--once` run from cron that
  overlaps the last, stops with an error and touches nothing. The system drops the lock when
  the process ends, so a crash leaves a lock file that blocks nobody.
- **Links are not followed.** Update (#282): somebody else may be able to write to the folder.
  The lock file is created exclusively or, when it is left from an earlier run, opened only if
  it is a regular file; nothing is ever written to it. `processing`, `done` and `failed` must be
  real folders, checked at start and before each claim and move; with a link in their place the
  watcher does not start, or leaves the file where it is. A claimed file is checked again in
  `processing`, as it can be swapped after the scan. An error note is created exclusively, and a
  file goes to `failed` under a name whose note is free too. The checks are by path, as std has
  no `openat`: somebody who may rename the subfolders can still win a race between a check and
  its use.
- **Errors.** A failed file gets `<name>.error.txt` beside it in `failed` with the command,
  the error code, the message and the hint; the watcher goes on. One exception: the printer is
  unavailable and the driver had not begun to send a page (`JobControl::start_page`). The file
  then goes back to the folder, under a free name if a new file has taken its own, and waits.
  After a page was begun the file always goes to `failed`, with a note that it may be partly
  printed: a dropped link, a stall or a write time-out (a connected TCP printer that stops
  reading) does not say what came out. The link is then closed, so that the next file does not
  continue a broken page.
- **Reconnecting.** The watcher connects before each file and, while the printer is
  unavailable or answers with an error (`device_unavailable`, `device_error`: off, booting),
  tries again on each poll and says once that the printer is down. Any other error ends it. A
  wrong template, folder or printer address, or a printer whose model is not known, stops the
  watcher at start, before any file is touched.
- **Claim errors.** A file that cannot be moved into `processing` is "busy" only when it is
  gone or, on Windows, held by a writer (sharing violation); any other error is reported once
  per file, the file stays, and a `--once` run exits 1.
- **`--once`** prints what is ready and exits, with exit code 1 if a file failed. It is the
  form for cron and for the tests. Without it the watcher runs until Ctrl-C (SIGTERM too on
  Unix), which lets the current file finish; a second signal exits at once (130).
- **Output.** Text lines through `labely-i18n` (`cli-watch-*`), or with `--json` one JSON
  object per line: `{file, ok, moved_to, result | error}` and a last `{summary}`.
- **Policy.** The watcher's session is `Policy::restricted` to `processing`, the template file
  (update #282: not the whole folder and the template's folder; a document holds its images and
  data itself, so nothing beside it is read) and a `fake:` printer's directory (made at start, so that the root is its real path
  also behind a link), with printing allowed: the user named the printer,
  as with `labely print`. It is not `Policy::agent`: the user names the template, which may be
  hidden or lie in the app-data directory, and the producer names no paths. Files are read by `doc.open` and `data.attach_*`, so every path goes
  through `Ctx::check_path`. Each file is printed in a `Session::sibling` (new in core: the
  same services, directories and print queue, no documents).
- **`POST /print`** (`crates/mcp/src/print.rs`), on the studio's listener beside `/mcp`. The
  body is the `print.submit` params plus `template` (the `doc.open` path) and `data` (the
  `data.attach_csv` or `data.attach_xlsx` params, or `rows: [{column: value}]`, which becomes
  CSV text). The steps are `doc.open`, the attach, `device.connect` when `address` is given,
  `print.submit`. The answer is the command envelope, with `step` naming the failed command.
  Status: 200, 400 (`bad_params`), 401, 403 (`forbidden`), 404, 409 (`no_document`), 413, 415,
  502 (`device_error`), 503 (`device_unavailable`).
- **A job with a template has a session of its own.** `Executor::job_session` gives a sibling
  of the host's session under the agent policy; the studio's is restricted to the
  agent folders (ADR-0012) and reads "Allow agents to print" per request. The user's open
  documents are not touched, the job runs off the UI thread, and it shows in the studio's
  print queue and history.
  Without `template` the open document is printed as it is, through the agent path; `data` is
  then refused, because it would replace the document's data.
- **The open document is not waited for by default.** The studio answers an agent call on a 30 s
  deadline (`mcp_host::DEADLINE`). A waited print that outlives it would come back as
  `cancelled` (503) while the labels print, and a script that retries would print twice. So
  without `template` the job is always submitted with `wait: false` (`wait: true` is
  `bad_params`), and the 200 carries the `job_id`. `GET /print/{job_id}` (`job.get`, behind the
  same guard) gives its state. A job with a template runs off the UI thread with no deadline
  and waits by default. The studio drops a call whose deadline has passed without running it,
  so a 503 on this path means the job was not queued. Update (#261): the deadline now covers
  only the wait for the UI thread; `print.submit` and `device.connect` then run off it without
  one. The path still queues without waiting, so its answer stays the same. Update (#342):
  since the print itself has no deadline, `wait: true` is accepted without `template` too;
  without it the job is still only queued.
- **Guard.** The `/mcp` guard covers `/print`: loopback bind, the bearer token compared in
  constant time, a non-local `Origin` or `Host` refused (ADR-0005). In addition: only
  `POST`; the content type must be `application/json` (what a page can post without a preflight is refused); the print
  permission is checked before the body is read; the body is at most 2 MiB (`BODY_LIMIT`); no
  CORS header is set, and a preflight gets 401. Refusals on `/print` are JSON envelopes.
- **Mobile.** Out of scope (ADR-0042 parity): a phone has no CLI and runs no server. The
  phone surfaces for automation are AppFunctions and App Intents (ADR-0028, ADR-0033).

## Consequences
- No command or schema changed, so `API_VERSION` stays 3. `labely-core` gains
  `Session::sibling`; `labely-mcp` gains `Executor::job_session`, `HttpServer::print_url` and
  the dependency `http-body-util` 0.1.5 (already in the lock file through axum); the CLI turns
  on tokio's `signal` feature.
- The endpoint exists only while the studio runs with its MCP server on. There is no headless
  HTTP server (`labely serve`); a shared print server on the network would need TLS and its
  own access rules and is not part of this.
- `POST /print` jobs with a template do not appear in the studio's agent log, only in the
  print queue and history.
- A file whose link dropped during its first page is not retried, also when nothing came out:
  a person has to look. A printer that keeps stalling moves one file after another to
  `failed`.
- The lock file `.labely-watch.lock` stays in the watched folder. On a share whose file
  system has no locks the second watcher is not kept out; *unverified* which shares those are.
- A stalled writer (no write for longer than `--settle-ms`, file not locked) is not told from
  a finished one. Writers that cannot rename should get a longer settle time.
- *Unverified* on Windows and Linux here: the tests ran on macOS; CI runs them on all three.
  The watcher has printed on the simulator and the fake printer only, not on hardware.
