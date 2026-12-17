//! Closing the window and quits from the system.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{add_rect, close_window, harness, new_doc, options};

#[test]
fn window_close_asks_about_each_unsaved_document() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    // Alpha is saved, Beta and Gamma have changes and no file.
    new_doc(&mut h, "Alpha");
    add_rect(&mut h);
    let alpha_file = dir.path().join("alpha.labely");
    assert!(
        h.state_mut()
            .run("doc.save", json!({"path": alpha_file}))
            .ok
    );
    new_doc(&mut h, "Beta");
    add_rect(&mut h);
    let beta = h.state().session.active_doc_id().unwrap().to_owned();
    new_doc(&mut h, "Gamma");
    add_rect(&mut h);
    let gamma = h.state().session.active_doc_id().unwrap().to_owned();

    // The close is refused and the first unsaved document is asked about, in front.
    assert!(close_window(&mut h));
    assert_eq!(
        h.state().ui.dialog,
        Some(Dialog::ConfirmClose(beta.clone()))
    );
    assert_eq!(h.state().session.active_doc_id(), Some(beta.as_str()));
    // "Cancel" keeps the window and every document.
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert_eq!(h.state().ui.dialog, None);
    assert_eq!(h.state().session.doc_ids().count(), 3);

    // "Don’t save" moves on to the next document. A save that does not happen (no file
    // dialogs in tests) keeps the window; nothing was closed or lost on the way.
    assert!(close_window(&mut h));
    h.get_by_label("Don’t save").click();
    h.run();
    assert_eq!(
        h.state().ui.dialog,
        Some(Dialog::ConfirmClose(gamma.clone()))
    );
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert_eq!(h.state().ui.dialog, None);
    assert!(h.state().session.is_dirty(Some(&beta)));
    assert!(h.state().session.is_dirty(Some(&gamma)));

    // With a file, "Save" writes Gamma; with Beta skipped the window may close.
    let gamma_file = dir.path().join("gamma.labely");
    assert!(
        h.state_mut()
            .run("doc.save", json!({"path": gamma_file}))
            .ok
    );
    add_rect(&mut h);
    assert!(close_window(&mut h));
    h.get_by_label("Don’t save").click();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(!h.state().session.is_dirty(Some(&gamma)));
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert_eq!(h.state().ui.dialog, None);
    // The close the app then asks for goes through.
    assert!(!close_window(&mut h));
}

#[test]
fn window_close_without_unsaved_work_is_not_held_up() {
    let mut h = harness(LabelyApp::new(None, options()));
    h.run();
    // An empty new document is not worth asking about.
    new_doc(&mut h, "Empty");
    close_window(&mut h);
    assert_eq!(h.state().ui.dialog, None);
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!close_window(&mut h));
}

#[test]
fn window_close_asks_before_stopping_print_jobs() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(None, options());
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Queued", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let file = dir.path().join("queued.labely");
    assert!(app.run("doc.save", json!({"path": file})).ok);
    let address = format!("fake:{}", dir.path().join("out").display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    // A paused queue keeps the job waiting.
    app.session.jobs().set_paused(true);
    let env = app.run("print.submit", json!({"address": address, "wait": false}));
    assert!(env.ok, "{:?}", env.error);
    let job = app.session.jobs().list()[0].id.clone();
    let mut h = harness(app);
    h.run();

    assert!(close_window(&mut h));
    assert_eq!(h.state().ui.dialog, Some(Dialog::ConfirmQuit));
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert_eq!(h.state().ui.dialog, None);

    assert!(close_window(&mut h));
    h.get_by_label("Quit anyway").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!close_window(&mut h));
    h.state().session.jobs().cancel(&job).unwrap();
}

thread_local! {
    /// What the studio told the system about the quits it asked for, in this test.
    static SYSTEM_QUIT_REPLIES: std::cell::RefCell<Vec<bool>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn note_system_quit_reply(goes_ahead: bool) {
    SYSTEM_QUIT_REPLIES.with_borrow_mut(|r| r.push(goes_ahead));
}

fn system_quit_replies() -> Vec<bool> {
    SYSTEM_QUIT_REPLIES.with_borrow(Clone::clone)
}

/// The system asks the studio to quit (macOS: the Dock's Quit, a logout), which arrives
/// without a close request.
fn system_quit(h: &mut Harness<'_, LabelyApp>) {
    h.state_mut().request_system_quit();
    h.run();
}

/// Issue #178: a quit from the system asks the same questions as closing the window, and
/// the system hears the answer once: cancelled, or going ahead.
#[test]
fn system_quit_asks_about_unsaved_documents_and_reports_the_answer() {
    use labely_studio::app::Dialog;
    let mut app = LabelyApp::new(None, options());
    app.system_quit_reply = Some(note_system_quit_reply);
    let mut h = harness(app);
    h.run();
    new_doc(&mut h, "Beta");
    add_rect(&mut h);
    let beta = h.state().session.active_doc_id().unwrap().to_owned();

    // The system waits while the question is open.
    system_quit(&mut h);
    assert_eq!(
        h.state().ui.dialog,
        Some(Dialog::ConfirmClose(beta.clone()))
    );
    assert_eq!(system_quit_replies(), Vec::<bool>::new());
    // "Cancel" keeps the studio and cancels the logout.
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert_eq!(system_quit_replies(), [false]);
    // The answer is given once.
    h.run();
    assert_eq!(system_quit_replies(), [false]);

    // A save that does not happen (no file dialogs in tests) cancels it as well.
    system_quit(&mut h);
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(h.state().ui.quit, None);
    assert!(h.state().session.is_dirty(Some(&beta)));
    assert_eq!(system_quit_replies(), [false, false]);

    // "Don’t save" answers the last question: the quit goes ahead.
    system_quit(&mut h);
    h.get_by_label("Don’t save").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert_eq!(system_quit_replies(), [false, false, true]);
    h.run();
    assert_eq!(system_quit_replies(), [false, false, true]);
}

#[test]
fn system_quit_without_unsaved_work_goes_ahead_at_once() {
    let mut app = LabelyApp::new(None, options());
    app.system_quit_reply = Some(note_system_quit_reply);
    let mut h = harness(app);
    h.run();
    new_doc(&mut h, "Empty");
    system_quit(&mut h);
    assert_eq!(h.state().ui.dialog, None);
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert_eq!(system_quit_replies(), [true]);
}

#[test]
fn system_quit_asks_before_stopping_print_jobs() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(None, options());
    app.system_quit_reply = Some(note_system_quit_reply);
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Queued", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let file = dir.path().join("queued.labely");
    assert!(app.run("doc.save", json!({"path": file})).ok);
    let address = format!("fake:{}", dir.path().join("out").display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    // A paused queue keeps the job waiting.
    app.session.jobs().set_paused(true);
    let env = app.run("print.submit", json!({"address": address, "wait": false}));
    assert!(env.ok, "{:?}", env.error);
    let job = app.session.jobs().list()[0].id.clone();
    let mut h = harness(app);
    h.run();

    system_quit(&mut h);
    assert_eq!(h.state().ui.dialog, Some(Dialog::ConfirmQuit));
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(system_quit_replies(), [false]);

    system_quit(&mut h);
    h.get_by_label("Quit anyway").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert_eq!(system_quit_replies(), [false, true]);
    h.state().session.jobs().cancel(&job).unwrap();
}

/// The system is answered only when it asked: a quit the user started tells it nothing,
/// and one the system joins while a question is open is answered with that question.
#[test]
fn system_quit_is_answered_only_when_the_system_asked() {
    let mut app = LabelyApp::new(None, options());
    app.system_quit_reply = Some(note_system_quit_reply);
    let mut h = harness(app);
    h.run();
    new_doc(&mut h, "Beta");
    add_rect(&mut h);

    assert!(close_window(&mut h));
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(system_quit_replies(), Vec::<bool>::new());

    // The window is closing and the question is open when the system asks too.
    assert!(close_window(&mut h));
    system_quit(&mut h);
    assert_eq!(system_quit_replies(), Vec::<bool>::new());
    h.get_by_label("Don’t save").click();
    h.run();
    assert_eq!(system_quit_replies(), [true]);
}

/// Issue #274: the connection file goes with the confirmed quit, not only when the app is
/// dropped: a quit from the system on macOS ends the process without that.
#[test]
fn a_confirmed_quit_removes_the_connection_file() {
    let dir = tempfile::tempdir().unwrap();
    let conn = dir.path().join("mcp-connection.json");
    let mut h = harness(LabelyApp::new(
        None,
        StudioOptions {
            mcp: true,
            mcp_port: 0,
            connection_file: Some(conn.clone()),
            ..options()
        },
    ));
    let ctx = h.ctx.clone();
    h.state_mut().start_mcp(&ctx);
    assert!(conn.is_file());
    h.run();
    system_quit(&mut h);
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!conn.exists());
}
