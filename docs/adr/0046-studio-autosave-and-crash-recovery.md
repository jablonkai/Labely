# ADR-0046: Autosave and crash recovery in the studio

- Status: proposed
- Date: 2026-12-12

## Context
The phone shells save after every command; the studio kept unsaved work in memory only
(issue #115). A crash, a killed process or a power cut lost every change since the last save,
which is also how the quit and close faults of #69 and #70 ended. The studio asks about unsaved
documents on close and quit, so only an exit that skips those questions needs covering.

Rejected: saving into the user's file on a timer (it overwrites a file the user did not ask to
change, and an untitled document has none); a copy next to the user's file (it litters synced
and shared folders, and fails in read-only ones); a `doc.recover` command (a new schema and a
new agent surface for something only the studio does to its own data directory).

## Decision
- **Where.** `<app-data>/recovery/<session>/<doc_id>.labely-recovery`
  (`crates/studio/src/recovery.rs`, `StudioOptions::recovery_dir`). `<session>` is
  `<pid>-<start ms>-<n>`; the directory is created with the first copy. Never next to the
  user's file.
- **Format.** One header line, `{"recovery":1,"path":…}` with the document's file if it has
  one, then the document as `doc.save` writes it (`labely_core::file::to_json`). Reading goes
  through `file::from_json`, so a copy passes the same checks as an opened file (#71). Nothing
  else is stored: no printer, no print job, no history, no secret.
- **Atomic.** A copy is written to `<name>.tmp`, synced and renamed over the old one.
- **When.** Each frame `LabelyApp::autosave` compares the documents that need saving
  (`needs_save`: dirty, and not a new document nobody has worked on: no file, no elements,
  data, serials or variables, nothing to undo, and not restored) with the copies, by `Arc`
  identity. A document that changed is written `AUTOSAVE_AFTER` (3 s) after the first change not yet
  copied. Until then the frame asks for one `request_repaint_after`; with nothing to write it
  asks for nothing, so the idle window stays idle (#76).
- **Off the UI thread.** The frame hands the document `Arc` to a writer thread
  (`labely-recovery`), which serialises and writes. Images are not copied on the UI thread
  (#98). Removals go through the same thread, so they stay in order with the writes.
- **Removal.** A copy goes as soon as its document no longer needs saving: after a save, after
  closing with "Don't save", after undoing back to the saved state. A quit with every question
  answered removes the session directory (`Recovery::finish`). Nothing is tidied in `Drop`, so
  a panic leaves the copies.
- **Ownership.** A running studio holds an exclusive lock on `<session>/lock`
  (`std::fs::File::try_lock`; the system lets it go when the process ends, also after a
  crash). At start-up the studio takes only directories whose lock it gets, and keeps those
  locks while it asks. A directory without a lock file, or one whose lock fails for another
  reason, is left alone. Two studios do not take or delete each other's copies.
- **The offer.** When copies were found, a dialog lists the documents (name and file) with
  "Restore" and "Discard", for all of them at once. Quitting without an answer keeps them for
  the next start.
  - *Restore:* each document opens through `Session::adopt_unsaved`: unsaved, with its name
    and its file path, no undo history. The user's file is not read or written until the user
    saves. The copy moves into the new session's directory, so the document stays covered. A
    copy that cannot be moved is kept, locked and updated where it is.
  - *Discard:* the copies are deleted.
- **Unreadable copies.** A copy that does not read, parse or validate is skipped, renamed to
  `*.unreadable` (kept for a rescue by hand, not offered again) and reported once in the status
  line. Start-up goes on.
- **`Session::adopt_unsaved` is not a command.** It is a frontend call like
  `set_template_dir`: agents cannot reach it, and it writes no journal entry. The studio
  reads and writes the recovery directory itself, outside `Ctx::check_path`; no path in it
  comes from a user or an agent (ADR-0012).
- **No setting.** Autosave is always on; the issue asks for none.

## Consequences
- At most the last 3 s of changes, plus a write in flight, are lost in a crash. Undo history
  is not restored.
- No command schema changed, so `API_VERSION` stays as it is. Five new strings in the ten
  locales.
- A failed write (disk full, no app-data directory) is logged with `tracing::warn` and not
  shown; the document counts as copied until its next change.
- On a file system without file locks the copies are written but no studio offers them.
- `*.unreadable` files and their directory stay until the user deletes them.
- Tests: five egui_kittest cases in `crates/studio/tests/ui/recovery.rs` on temporary directories, with
  the time passed in. Not run in the packaged app: a real crash, a second running studio, and
  Windows and Linux file locks (the tests ran on macOS).
- Update (#178): the Dock's Quit, a logout and a shutdown on macOS skipped the questions as
  well. They ask now (ADR-0047), so the copies are for a crash or a killed process again.
