# ADR-0047: A quit from the system on macOS

- Status: proposed
- Date: 2026-12-13

## Context
The studio asks about unsaved documents and unfinished print jobs when its window closes and
when its own Quit menu item is used (issue #69, `mac_menu.rs`). On macOS the Dock's Quit, a
logout, a restart and a shutdown send `terminate:` to the application instead, with no close
request (issue #178). winit 0.30.13 owns the application delegate and implements
`applicationWillTerminate:` but not `applicationShouldTerminate:`, so the studio ended without
a question: unsaved documents were left to the recovery copies of ADR-0046, and a running
print job was cut off.

winit 0.30 has no hook for it. Rejected: a delegate of our own (winit reads its state from the
delegate it set, and replacing it breaks the event loop); a handler for the quit Apple event
(it needs an Objective-C object as well, and replaces AppKit's own handling of logout);
answering `NSTerminateCancel` and quitting afterwards ourselves (a logout is then cancelled
even when the user picks "Save" or "Don't save").

## Decision
- **Add the method to winit's delegate class.** `crates/studio/src/mac_terminate.rs` adds
  `applicationShouldTerminate:` to the class of `NSApplication.delegate` with
  `class_addMethod`, once the application runs. It replaces nothing: when the class already
  has the method (a later winit), it does nothing and logs a warning, and the studio behaves
  as before. The same when there is no delegate.
- **Unsafe code, in one module.** The workspace denies `unsafe_code`; this module allows it
  for two calls (the function pointer cast and `class_addMethod`), each with its reason. The
  rest goes through the safe `objc2` and `objc2-app-kit` API. Both crates are already in the
  dependency tree (eframe, muda); they are used only by `labely-studio` (ADR-0003).
- **The system waits (`NSTerminateLater`).** The handler calls
  `labely_studio::app::ask_system_quit`, asks for a repaint and returns `NSTerminateLater`.
  When a quit is already confirmed it returns `NSTerminateNow`.
- **The same questions.** The next frame starts the quit of #69
  (`LabelyApp::request_system_quit`): one question per unsaved document, then the print-job
  question. `UiState::system_quit` notes that the system waits.
- **One answer.** `LabelyApp::quit_step` answers through `LabelyApp::system_quit_reply`
  (`replyToApplicationShouldTerminate:`), once: `true` when every question is answered, after
  the recovery copies are removed (`Recovery::finish`); `false` when the user picks "Cancel"
  or a save does not happen. So a logout goes on after "Save" or "Don't save" and is
  cancelled by "Cancel". A quit the user started is not reported.
- **No new text.** The dialogs are the existing ones.

## Consequences
- Other platforms are unchanged: the module, the two dependencies and the reply are macOS
  only; `system_quit_reply` stays `None` elsewhere.
- The hook depends on winit's delegate being an Objective-C class without
  `applicationShouldTerminate:`. A winit that adds it switches the hook off (with a warning);
  the handling then needs a new look.
- While the system waits, AppKit runs the event loop inside `terminate:`
  (`-[NSApplication _shouldTerminate]`). After the answer `true` AppKit ends the process;
  winit's `applicationWillTerminate:` runs first.
- No command schema changed, so `API_VERSION` stays as it is. No new strings.
- Tests: four egui_kittest cases in `crates/studio/tests/ui/quit.rs` for the questions and the
  answer (cancelled, a save that did not happen, going ahead, print jobs, a quit the user
  started).
- Run on macOS 27 with the debug build and a quit Apple event
  (`NSRunningApplication.terminate()`, which is what the Dock sends): with nothing unsaved
  the studio answers at once and exits, and `mcp-connection.json` is removed; with an unsaved
  document it stays and waits inside `terminate:`, with the event loop running; with the
  recovery offer open it exits and keeps the offered copies.
- *Unverified:* answering the questions with the mouse during the wait, the Dock menu itself,
  and a logout, restart or shutdown; the checks ran with the screen locked. Not run in the
  packaged app (`cargo xtask package`).
