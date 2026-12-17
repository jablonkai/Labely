# Automation: watch folder and HTTP print

Two ways to print from a system that can only write a file or call a URL (ADR-0051). For a
shell script, `labely print --data` is enough; for an AI agent, see
[agents/usage.md](agents/usage.md).

## Watch folder

```sh
labely watch ~/labels/inbox --template shipping.labely -p ble:<id>
```

Every data file dropped into the folder (`.csv`, `.tsv`, `.xlsx`, `.xls`, `.ods`, or `.vcf`
contacts) is printed with the template, one label per row or contact, with the columns bound
as `{{column}}`. The file then
moves to `inbox/done`, or to `inbox/failed` with `<name>.error.txt` beside it. A file that
fails does not stop the watcher.

- **Deliver files whole.** Write to a temporary name (`orders.csv.part`, `.orders.csv`) and
  rename it when it is complete. A file under its final name is taken when it is not empty
  and the watcher has seen it unchanged for `--settle-ms` (default 2000). `--once` has one
  look and goes by the modification time, so there the clocks must agree.
- **No reprints.** A file is moved to `inbox/processing` before it prints and is never taken
  twice. A name already in `done` or `failed`, also that of an `.error.txt`, gets a number
  (`orders-2.csv`): nothing there is replaced. After a crash,
  what is left in `processing` goes to `failed`: it may be partly printed.
- **Printer away.** When the printer is off or reports an error while it starts up, files wait
  in the folder and print when it is back. A file that was taken but not sent goes back too,
  under a new name (`orders-2.csv`) if its own is in use again. The printer must be reachable
  when the watcher starts, and its model known (`?model=<id>` in the address).
- **Printing broke off.** When the printer drops out, or stops taking data, after a page was
  begun, the file goes to `failed` and is not retried. Its `.error.txt` says that it may be
  partly printed: check the labels before you drop it in again.
- **Options.** The print options of `labely print`: `--copies`, `--copies-column`,
  `--density`, `--cut`, `--var name=value`, and so on. `--interval-ms` sets how often the
  folder is looked at.
- **`--once`** prints what is ready and exits (exit code 1 if a file failed), for cron or a
  scheduled task. Without it, Ctrl-C stops the watcher after the current file.
- **`--json`** (before `watch`) writes one JSON object per line: `{"file", "ok", "moved_to",
  "result"}` or `{"file", "ok": false, "moved_to", "command", "error"}`, and a last
  `{"summary": {"printed", "failed", "waiting"}}`.

One watcher runs per folder: it holds a lock on `.labely-watch.lock` in the folder, and a
second one (also a `--once` run that overlaps the last) stops with an error. Only files
directly in the folder are looked at; links and subfolders are not. The lock file and the
`processing`, `done` and `failed` folders must not be links either (on Windows also not
junctions): the watcher does not start with one, and when one appears later, the data files stay
where they are. A file that cannot be
moved to `processing` (for example a read-only folder) is reported, left in place, and makes
a `--once` run exit with 1.

The watcher reads only the template file and the files it has moved to `processing`. If other
users can write to the folder, they decide what is printed; give write access only to the
systems that deliver files.

## HTTP: `POST /print`

The studio serves `POST http://127.0.0.1:7878/print` beside its MCP endpoint, while "MCP
server" is on. It prints only while **Allow agents to print** is ticked.

```sh
TOKEN=$(jq -r .token "<app-data>/mcp-connection.json")
curl -s http://127.0.0.1:7878/print \
  -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"template": "/Users/me/Documents/Labely/shipping.labely",
       "data": {"rows": [{"name": "Ada", "city": "London"}]},
       "address": "ble:<id>", "copies": 2}'
```

The connection file holds the `/mcp` URL (the port can differ from 7878) and the token; both
change when the studio restarts. `/print` is on the same host and port. Call it as `127.0.0.1`
or `localhost`: a request whose `Host` is another name is refused, also when that name leads to
this computer.

| Field | Meaning |
|---|---|
| `template` | Path of the document to print. Must be below a folder agents may use (Settings → Agents, or `--agent-root`; default: `Documents/Labely`), and not hidden. Without it the document open in the studio is printed, by default as a queued job: see below. |
| `data` | The records, one label each: `{"rows": [{column: value}]}`, `{"path": file}` (CSV or spreadsheet below the roots; `sheet`, `header`, `delimiter` as in `data.attach_*`) or `{"text": csv}`. Needs `template`. |
| everything else | The `print.submit` params: `address`, `copies`, `records`, `count`, `copies_column`, `density`, `variables`, `cut`, `wait`, … See [agents/tools.md](agents/tools.md). |

The answer is the command envelope ([agents/usage.md](agents/usage.md#envelopes)):
`{"ok": true, "result": {"job_id", "state", "labels", …}, "warnings": []}`, or
`{"ok": false, "error": {"code", "message", "hint"}, "step": "<failed command>"}`.

**Without `template`** the call does not wait for the printer: it answers 200 as soon as the
job is queued, with `result.job_id` and `result.state` (`queued` or `printing`). With
`"wait": true` it answers when the job has ended, as a template job does. Ask for the outcome
of a queued job with

```sh
curl -s http://127.0.0.1:7878/print/<job_id> -H "Authorization: Bearer $TOKEN"
```

which returns the job (`state`: `queued`, `printing`, `done`, `failed` or `cancelled`,
`pages_done`, `error`). The same works after a template job sent with `"wait": false`. Do
not send a print again because an answer was slow or lost: look the job up first.

| Status | When |
|---|---|
| 200 | Printed; or queued, with `"wait": false` (the default without `template`). |
| 400 | The body is not the JSON described above, or the request has no `Host` header or several (`bad_params`). |
| 401 | No or wrong bearer token. |
| 403 | Printing is not allowed, a path is outside the roots, or the `Origin` or `Host` is not local. |
| 404 | The template or data file does not exist. |
| 409 | No `template` and no document is open. |
| 413 | The body is larger than 2 MiB; pass a large table as `data.path`. |
| 415 | The content type is not `application/json`. |
| 502, 503 | The printer reported an error, or is not reachable. |

A job with a template does not touch the documents open in the studio; it appears in the
print queue and the history. The endpoint listens on loopback only and sets no CORS header,
so a web page cannot call it. Keep the token out of scripts that others can read.
