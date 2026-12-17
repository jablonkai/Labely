//! The print queue, the history and job messages.

use egui_kittest::kittest::Queryable;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{harness, options, settle_devices};

/// A job that finishes before any frame saw it queued is still reported.
#[test]
fn job_finished_between_frames_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(None, options());
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Fast job", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let address = format!("fake:{}", dir.path().join("out").display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    let env = app.run("print.submit", json!({"address": address}));
    assert!(env.ok, "{:?}", env.error);
    let job = app.session.jobs().list()[0].id.clone();
    app.session.jobs().wait(&job, None).unwrap();
    let mut h = harness(app);
    h.run();
    assert!(
        h.state()
            .ui
            .status
            .as_ref()
            .is_some_and(|s| s.text == "Printed: Fast job"),
        "{:?}",
        h.state().ui.status
    );
}

/// Issue #107: the open History page lists a job as soon as it finishes, and keeps its search.
#[test]
fn history_page_refreshes_when_a_job_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Late job", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let address = format!("fake:{}", dir.path().join("out").display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    let mut h = harness(app);
    h.run();
    labely_studio::jobs::open_history(h.state_mut());
    h.run();
    assert!(h.state().ui.home);
    assert!(h.query_by_label("Late job").is_none());
    h.state_mut().ui.history.as_mut().unwrap().query = "late".into();

    let env = h
        .state_mut()
        .run("print.submit", json!({"address": address, "wait": false}));
    assert!(env.ok, "{:?}", env.error);
    let job = h.state().session.jobs().list()[0].id.clone();
    h.state().session.jobs().wait(&job, None).unwrap();
    h.run();
    assert!(h.state().ui.home);
    assert_eq!(h.state().ui.home_page, labely_studio::home::Page::History);
    assert!(h.query_by_label("Late job").is_some());
    let view = h.state().ui.history.as_ref().unwrap();
    assert_eq!(view.entries.len(), 1);
    assert_eq!(view.query, "late", "the search survives the refresh");
}

/// Issue #107: when two jobs finish in one frame, the failure is the one reported.
#[test]
fn failed_job_message_is_not_overwritten_by_a_later_success() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Two jobs", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    let out = dir.path().join("out");
    let address = format!("fake:{}", out.display());
    assert!(app.run("device.connect", json!({"address": address})).ok);
    // A file where the first job's directory belongs makes that job fail; the second prints.
    std::fs::write(out.join("job-0001"), b"").unwrap();
    for _ in 0..2 {
        let env = app.run("print.submit", json!({"address": address, "wait": false}));
        assert!(env.ok, "{:?}", env.error);
    }
    let jobs = app.session.jobs().list();
    for j in &jobs {
        app.session.jobs().wait(&j.id, None).unwrap();
    }
    let states: Vec<_> = app.session.jobs().list().iter().map(|j| j.state).collect();
    assert_eq!(
        states,
        [
            labely_core::jobs::JobState::Failed,
            labely_core::jobs::JobState::Done
        ]
    );
    let mut h = harness(app);
    h.run();
    let status = h.state().ui.status.as_ref().unwrap();
    assert!(status.error, "{status:?}");
    assert!(status.text.starts_with("failed: "), "{status:?}");
}

#[test]
fn print_queue_panel_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = LabelyApp::new(
        None,
        StudioOptions {
            history_dir: Some(dir.path().join("history")),
            ..options()
        },
    );
    assert!(
        app.run(
            "doc.new",
            json!({"name": "Queue test", "width_mm": 30, "height_mm": 20})
        )
        .ok
    );
    app.ui.print.address = format!("fake:{}", dir.path().join("out").display());
    app.ui.dialog = Some(labely_studio::app::Dialog::Print);
    let mut h = harness(app);
    h.run();
    // The dialog's Print button queues the job and opens the printers panel.
    h.get_by_label("Print 1 label").click();
    // The printer is connected first, off the UI thread.
    settle_devices(&mut h);
    // Fixed steps: the UI keeps repainting while the job is busy.
    h.run_steps(3);
    assert!(h.state().ui.dialog.is_none());
    assert!(h.state().ui.show_printers);
    let job = h.state().session.jobs().list()[0].id.clone();
    h.state().session.jobs().wait(&job, None).unwrap();
    h.run();
    assert!(h.query_by_label("Print jobs").is_some());
    assert!(
        h.state()
            .ui
            .status
            .as_ref()
            .is_some_and(|s| s.text == "Printed: Queue test"),
        "{:?}",
        h.state().ui.status
    );
    assert!(dir.path().join("out/job-0001/page-01.png").is_file());

    // History page: the entry's menu reopens the printed document.
    h.get_by_label("Print history…").click();
    h.run();
    assert!(h.query_by_label("Queue test").is_some());
    h.get_by_label("···").click();
    h.run();
    h.get_by_label("Open").click();
    h.run();
    assert!(h.state().ui.dialog.is_none());
    assert!(!h.state().ui.home, "the reopened document is in front");
    assert_eq!(h.state().session.doc(None).unwrap().name, "Queue test");
    assert_eq!(h.state().session.doc_ids().count(), 2);
}
