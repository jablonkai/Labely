//! Print queue and print history (ADR-0019).

use labely_core::ErrorCode;
use labely_core::services::DeviceError;
use labely_testkit::{FAKE_ADDRESS, TestKit, test_kit};
use serde_json::{Value, json};

use crate::{err, ok};

fn kit_with_label() -> TestKit {
    let mut kit = test_kit();
    let s = &mut kit.session;
    ok(
        s,
        "doc.new",
        json!({"name": "Shelf", "width_mm": 40, "height_mm": 20, "printer_model": "test.fake"}),
    );
    ok(
        s,
        "element.add_rect",
        json!({"x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5}),
    );
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    kit
}

fn state(v: &Value) -> &str {
    v["state"].as_str().unwrap()
}

#[test]
fn waited_print_reports_job() {
    let mut kit = kit_with_label();
    let r = ok(&mut kit.session, "print.submit", json!({"copies": 2}));
    assert_eq!(state(&r), "done");
    assert_eq!(r["job_id"], "job-1");
    assert_eq!(r["pages_printed"], 2);
    let jobs = ok(&mut kit.session, "job.list", json!({}));
    assert_eq!(jobs["paused"], false);
    assert_eq!(jobs["jobs"][0]["doc_name"], "Shelf");
    assert_eq!(jobs["jobs"][0]["pages_total"], 2);
    assert!(jobs["jobs"][0]["finished_at"].is_string());

    kit.devices.fail_next_print(DeviceError::Printer {
        message: "lid open".into(),
        hint: "close the lid".into(),
    });
    let e = err(&mut kit.session, "print.submit", json!({}));
    assert_eq!(e.code, ErrorCode::DeviceError);
    assert_eq!(e.hint.as_deref(), Some("close the lid"));
    let j = ok(&mut kit.session, "job.get", json!({"id": "job-2"}));
    assert_eq!(state(&j), "failed");
    assert_eq!(j["error"]["code"], "device_error");
    // What a caller may send again without printing a label twice.
    let jobs = kit.session.jobs();
    assert!(jobs.page_started("job-1").unwrap());
    assert!(!jobs.page_started("job-2").unwrap());
    assert!(jobs.page_started("job-3").is_err());
}

#[test]
fn queue_pause_resume_and_cancel() {
    let mut kit = kit_with_label();
    kit.devices.hold_prints(true);
    let s = &mut kit.session;
    let a = ok(s, "print.submit", json!({"wait": false, "copies": 3}));
    assert_eq!(a["job_id"], "job-1");
    assert_eq!(a["pages_printed"], 0);
    assert!(kit.devices.wait_held(), "job-1 reached the printer");
    let j = ok(s, "job.get", json!({"id": "job-1"}));
    assert_eq!(state(&j), "printing");
    assert_eq!(j["pages_done"], 1, "live progress");

    assert_eq!(ok(s, "job.pause", json!({}))["paused"], true);
    let e = err(s, "print.submit", json!({}));
    assert_eq!(
        e.param.as_deref(),
        Some("wait"),
        "a waited print on a paused queue"
    );
    ok(s, "print.submit", json!({"wait": false}));
    ok(s, "print.submit", json!({"wait": false}));

    // Cancel a queued job, then the running one.
    let c = ok(s, "job.cancel", json!({"id": "job-2"}));
    assert_eq!(state(&c), "cancelled");
    assert_eq!(
        err(s, "job.cancel", json!({"id": "job-2"})).code,
        ErrorCode::BadParams
    );
    ok(s, "job.cancel", json!({"id": "job-1"}));
    let j = ok(s, "job.wait", json!({"id": "job-1", "timeout_ms": 5000}));
    assert_eq!(state(&j), "cancelled");
    assert_eq!(j["error"]["code"], "cancelled");

    // Paused: job-3 does not start.
    let j = ok(s, "job.wait", json!({"id": "job-3", "timeout_ms": 50}));
    assert_eq!(state(&j), "queued");
    kit.devices.hold_prints(false);
    ok(s, "job.resume", json!({}));
    let j = ok(s, "job.wait", json!({"id": "job-3", "timeout_ms": 5000}));
    assert_eq!(state(&j), "done");
    assert_eq!(kit.devices.prints().len(), 1, "only job-3 printed");

    assert_eq!(ok(s, "job.clear", json!({}))["removed"], 3);
    assert!(
        ok(s, "job.list", json!({}))["jobs"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        err(s, "job.get", json!({"id": "job-9"})).code,
        ErrorCode::NotFound
    );
    assert_eq!(
        err(s, "job.wait", json!({"id": "job-3", "timeout_ms": 700_000}))
            .param
            .as_deref(),
        Some("timeout_ms")
    );
}

#[test]
fn history_records_and_reopens() {
    let mut kit = kit_with_label();
    let s = &mut kit.session;
    assert_eq!(err(s, "job.history", json!({})).code, ErrorCode::Disabled);
    let dir = tempfile::tempdir().unwrap();
    s.set_history_dir(Some(dir.path().join("history")));

    ok(s, "print.submit", json!({"copies": 2}));
    ok(s, "doc.set_label", json!({"name": "Second"}));
    ok(s, "print.submit", json!({}));
    // A job cancelled before it started never reached a printer: no entry.
    ok(s, "job.pause", json!({}));
    ok(s, "print.submit", json!({"wait": false}));
    ok(s, "job.cancel", json!({"id": "job-3"}));
    ok(s, "job.resume", json!({}));

    let h = ok(s, "job.history", json!({}));
    assert_eq!(h["total"], 2);
    let entries = h["entries"].as_array().unwrap();
    assert_eq!(entries[0]["doc_name"], "Second", "newest first");
    assert_eq!(entries[1]["pages_printed"], 2);
    assert_eq!(entries[1]["state"], "done");
    assert_eq!(entries[1]["model"], "test.fake");
    let first = entries[1]["id"].as_str().unwrap().to_owned();
    let second = entries[0]["id"].as_str().unwrap().to_owned();
    assert_ne!(first, second);
    assert_eq!(
        ok(s, "job.history", json!({"limit": 1, "offset": 1}))["entries"][0]["id"],
        first
    );

    let o = ok(s, "job.history_open", json!({"id": first}));
    assert_eq!(o["name"], "Shelf");
    assert_eq!(s.doc(None).unwrap().name, "Shelf");
    assert_eq!(
        err(s, "job.history_open", json!({"id": "nope"})).code,
        ErrorCode::NotFound
    );

    assert_eq!(
        err(s, "job.history_delete", json!({"ids": ["nope"]})).code,
        ErrorCode::NotFound
    );
    let d = ok(s, "job.history_delete", json!({"ids": [first]}));
    assert_eq!(d["deleted"].as_array().unwrap().len(), 1);
    assert!(
        !dir.path()
            .join("history")
            .join(format!("{first}.labely"))
            .exists()
    );
    assert_eq!(ok(s, "job.history", json!({}))["total"], 1);
    ok(s, "job.history_clear", json!({}));
    assert_eq!(ok(s, "job.history", json!({}))["total"], 0);
}

/// Issue #285: a finished job does not rewrite what is there, and nothing gets lost.
#[test]
fn history_appends_to_a_log_and_a_deletion_folds_it_in() {
    use labely_core::jobs::{HISTORY_FILE, HISTORY_LOG};

    let mut kit = kit_with_label();
    let s = &mut kit.session;
    let dir = tempfile::tempdir().unwrap();
    s.set_history_dir(Some(dir.path().to_owned()));
    let (index, log) = (dir.path().join(HISTORY_FILE), dir.path().join(HISTORY_LOG));
    // An index from before the log, as older builds wrote it.
    let old = r#"[{"id": "20250101-000000", "printed_at": "2025-01-01 00:00:00",
        "doc_name": "Old", "address": "fake", "labels": 1, "copies": 1,
        "pages_printed": 1, "state": "done"}]"#;
    std::fs::write(&index, old).unwrap();
    for _ in 0..3 {
        ok(s, "print.submit", json!({}));
    }
    // The worker writes the entry after the job is done; `job.history` waits for it.
    assert_eq!(ok(s, "job.history", json!({}))["total"], 4);
    assert_eq!(std::fs::read_to_string(&index).unwrap(), old);

    // A crash in the middle of a line costs that line only.
    let mut text = std::fs::read_to_string(&log).unwrap();
    text.push_str("\n{\"id\": \"2025");
    std::fs::write(&log, text).unwrap();
    ok(s, "print.submit", json!({}));

    let ids = |s: &mut labely_core::Session| -> Vec<String> {
        let h = ok(s, "job.history", json!({}));
        let entries = h["entries"].as_array().unwrap();
        entries
            .iter()
            .map(|e| e["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let all = ids(s);
    assert_eq!(all.len(), 5);
    assert_eq!(all[4], "20250101-000000", "newest first");

    let kept_log = std::fs::read(&log).unwrap();
    ok(s, "job.history_delete", json!({"ids": [all[4]]}));
    assert_eq!(ids(s), all[..4]);
    assert!(!log.exists());
    // A log that could not be removed repeats nothing.
    std::fs::write(&log, kept_log).unwrap();
    assert_eq!(ids(s), all[..4]);
    ok(s, "print.submit", json!({}));
    assert_eq!(ids(s)[1..], all[..4]);
}

#[test]
fn observer_sees_every_change_in_order() {
    use std::sync::{Arc, Mutex};

    use labely_core::jobs::{JobInfo, JobState};

    let mut kit = kit_with_label();
    let seen: Arc<Mutex<Vec<JobInfo>>> = Arc::default();
    let sink = Arc::clone(&seen);
    kit.session
        .jobs()
        .set_observer(Some(Arc::new(move |j: &JobInfo| {
            sink.lock().unwrap().push(j.clone());
        })));
    ok(&mut kit.session, "print.submit", json!({"copies": 2}));

    let seen = seen.lock().unwrap().clone();
    let mut states: Vec<JobState> = seen.iter().map(|j| j.state).collect();
    states.dedup();
    assert_eq!(
        states,
        [JobState::Queued, JobState::Printing, JobState::Done],
        "{seen:?}"
    );
    assert!(seen.iter().all(|j| j.id == "job-1"));
    assert!(
        seen.iter()
            .any(|j| j.state == JobState::Printing && j.pages_done == 2),
        "{seen:?}"
    );
    assert_eq!(seen.last().map(|j| j.pages_done), Some(2));

    kit.session.jobs().set_observer(None);
    ok(&mut kit.session, "print.submit", json!({}));
}

/// Run `id` on a shared session (as MCP and the phone engine do) and return its envelope.
fn shared(
    s: &std::sync::Mutex<labely_core::Session>,
    id: &str,
    params: Value,
) -> labely_core::Envelope {
    labely_core::execute_shared(s, id, params)
}

#[test]
fn a_waited_print_does_not_hold_the_shared_session() {
    let TestKit {
        session, devices, ..
    } = kit_with_label();
    devices.hold_prints(true);
    let session = std::sync::Arc::new(std::sync::Mutex::new(session));
    let s2 = std::sync::Arc::clone(&session);
    let print = std::thread::spawn(move || shared(&s2, "print.submit", json!({})));
    assert!(devices.wait_held(), "the print reached the printer");
    assert!(
        session.try_lock().is_ok(),
        "the session is unlocked while the print waits"
    );

    // An edit, a query and a wait with a timeout are served, and the edit is undoable.
    let rect = json!({"x_mm": 10, "y_mm": 1, "width_mm": 5, "height_mm": 5});
    assert!(shared(&session, "element.add_rect", rect).ok);
    assert_eq!(
        session
            .lock()
            .unwrap()
            .doc(None)
            .unwrap()
            .elements()
            .count(),
        2
    );
    let j = shared(
        &session,
        "job.wait",
        json!({"id": "job-1", "timeout_ms": 20}),
    );
    assert_eq!(state(&j.result.unwrap()), "printing");
    assert!(session.lock().unwrap().can_undo(None));

    // The cancel gets through and ends the waited print.
    assert!(shared(&session, "job.cancel", json!({"id": "job-1"})).ok);
    let env = print.join().unwrap();
    assert_eq!(env.error.unwrap().code, ErrorCode::Cancelled);
    assert!(devices.prints().is_empty());

    // A waited print still reports its job when it is left to finish.
    devices.hold_prints(false);
    let done = shared(&session, "print.submit", json!({})).result.unwrap();
    assert_eq!(state(&done), "done");
    assert_eq!(done["job_id"], "job-2");
}

#[test]
fn printer_commands_do_not_hold_the_shared_session() {
    let TestKit {
        session, devices, ..
    } = kit_with_label();
    let session = std::sync::Arc::new(std::sync::Mutex::new(session));
    let commands = [
        ("device.scan", json!({})),
        ("device.connect", json!({"address": FAKE_ADDRESS})),
        ("device.status", json!({})),
        ("paper.detect", json!({})),
        ("device.calibrate", json!({})),
        ("device.settings", json!({})),
        ("device.set_settings", json!({"auto_off_level": 2})),
        ("device.disconnect", json!({})),
    ];
    let count = commands.len();
    for (id, params) in commands {
        devices.hold_io(true);
        let s2 = std::sync::Arc::clone(&session);
        let io = std::thread::spawn(move || shared(&s2, id, params));
        assert!(devices.wait_held(), "{id} reached the printer");
        assert!(
            session.try_lock().is_ok(),
            "the session is unlocked during {id}"
        );
        let rect = json!({"x_mm": 10, "y_mm": 1, "width_mm": 5, "height_mm": 5});
        assert!(shared(&session, "element.add_rect", rect).ok, "{id}");
        assert!(shared(&session, "render.preview", json!({})).ok, "{id}");
        devices.hold_io(false);
        assert!(io.join().unwrap().ok, "{id}");
    }
    assert_eq!(
        session
            .lock()
            .unwrap()
            .doc(None)
            .unwrap()
            .elements()
            .count(),
        1 + count
    );
}

fn rect(x: u32) -> Value {
    json!({"x_mm": x, "y_mm": 1, "width_mm": 5, "height_mm": 5})
}

fn count(s: &std::sync::Mutex<labely_core::Session>, doc: &str) -> usize {
    let s = s.lock().unwrap();
    s.doc(Some(doc)).map_or(0, |d| d.elements().count())
}

/// Issue #342: a non-atomic batch leaves the session free while one of its steps waits, also
/// a step of a nested batch, and edits made meanwhile stay.
#[test]
fn a_batch_that_prints_does_not_hold_the_shared_session() {
    let TestKit {
        session, devices, ..
    } = kit_with_label();
    let session = std::sync::Arc::new(std::sync::Mutex::new(session));
    let print = json!({"id": "print.submit", "params": {}});
    let nested =
        json!({"id": "command.batch", "params": {"atomic": false, "steps": [print.clone()]}});
    for (i, waits) in [print, nested].into_iter().enumerate() {
        let before = count(&session, "doc1");
        devices.hold_prints(true);
        let s2 = std::sync::Arc::clone(&session);
        let steps = json!([
            {"id": "element.add_rect", "params": rect(10)},
            waits,
            {"id": "element.move", "params": {"id": "$0.id", "x_mm": 20, "y_mm": 2}},
            {"id": "element.move", "params": {"id": 999, "x_mm": 1, "y_mm": 1}},
            {"id": "element.add_rect", "params": rect(1)},
        ]);
        let batch = std::thread::spawn(move || {
            shared(
                &s2,
                "command.batch",
                json!({"atomic": false, "steps": steps}),
            )
        });
        assert!(devices.wait_held(), "the print reached the printer");
        assert!(session.try_lock().is_ok(), "the session is unlocked");
        assert_eq!(count(&session, "doc1"), before + 1, "step 0 is applied");
        let user = shared(&session, "element.add_rect", rect(15));
        assert!(user.ok, "{:?}", user.error);
        devices.hold_prints(false);

        let env = batch.join().unwrap();
        assert!(env.ok, "{:?}", env.error);
        let r = env.result.unwrap();
        assert_eq!((&r["completed"], &r["failed"]), (&json!(3), &json!(1)));
        assert_eq!(r["results"].as_array().unwrap().len(), 4, "it stopped: {r}");
        assert_eq!(r["results"][3]["error"]["code"], "not_found");
        assert_eq!(env.created.len(), 1);
        assert!(!env.created.contains(&user.created[0]));
        assert_eq!(env.warnings.len(), 1, "{:?}", env.warnings);
        assert_eq!(count(&session, "doc1"), before + 2);
        assert_eq!(devices.prints().len(), i + 1, "printed once");
    }
    let s = session.lock().unwrap();
    assert_eq!(s.undo_label(None), Some("element.move"));
}

/// The batch is refused as a whole, before any step, as in a session of its own.
#[test]
fn a_bad_batch_with_a_waiting_step_runs_nothing() {
    let TestKit {
        session, devices, ..
    } = kit_with_label();
    let session = std::sync::Mutex::new(session);
    for atomic in [true, false] {
        let env = shared(
            &session,
            "command.batch",
            json!({"atomic": atomic, "steps": [
                {"id": "print.submit", "params": {}},
                {"id": "paper.detect", "params": {}},
                {"id": "no.such", "params": {}}
            ]}),
        );
        assert!(!env.ok);
    }
    let mut steps = json!([{"id": "print.submit", "params": {}}]);
    for _ in 0..4 {
        steps = json!([{"id": "command.batch", "params": {"atomic": false, "steps": steps}}]);
    }
    let deep = json!({"atomic": false, "steps": steps});
    let env = shared(&session, "command.batch", deep);
    assert!(
        env.warnings.iter().any(|w| w.contains("nested too deeply")),
        "{env:?}"
    );
    assert!(devices.prints().is_empty());
}

/// Issue #342: an atomic batch that asks the printer leaves the session free, and applies as
/// one step or, when its document changed meanwhile, not at all.
#[test]
fn an_atomic_batch_that_asks_the_printer_applies_whole_or_not_at_all() {
    let TestKit {
        session, devices, ..
    } = kit_with_label();
    let session = std::sync::Arc::new(std::sync::Mutex::new(session));
    let size = json!({"width_mm": 30, "height_mm": 15});
    assert!(shared(&session, "doc.new", size.clone()).ok);
    assert!(shared(&session, "doc.activate", json!({"doc_id": "doc1"})).ok);
    // Run the batch, and `user` commands while it waits for the printer.
    let run = |steps: Value, user: &[(&str, Value)]| {
        devices.hold_io(true);
        let s2 = std::sync::Arc::clone(&session);
        let batch =
            std::thread::spawn(move || shared(&s2, "command.batch", json!({"steps": steps})));
        assert!(devices.wait_held(), "the batch reached the printer");
        assert!(session.try_lock().is_ok(), "the session is unlocked");
        for (id, params) in user {
            let env = shared(&session, id, params.clone());
            assert!(env.ok, "{id}: {:?}", env.error);
        }
        devices.hold_io(false);
        batch.join().unwrap()
    };
    let edit = json!([
        {"id": "element.add_rect", "params": rect(10)},
        {"id": "paper.detect", "params": {}},
        {"id": "element.move", "params": {"id": "$0.id", "x_mm": 20, "y_mm": 2}},
    ]);

    // The user edits the same label: their edit stays, the batch did nothing.
    let env = run(edit.clone(), &[("element.add_rect", rect(15))]);
    let e = env.error.expect("a conflict");
    assert_eq!(e.code, ErrorCode::Cancelled);
    assert!(e.message.ends_with("nothing was changed") && e.hint.is_some());
    assert_eq!(count(&session, "doc1"), 2);
    let journal = session.lock().unwrap().journal().len();

    // An edit of another label is no conflict, and the user keeps looking at it.
    assert!(shared(&session, "history.undo", json!({})).ok);
    let other = json!({"doc_id": "doc2", "x_mm": 1, "y_mm": 1, "width_mm": 5, "height_mm": 5});
    let env = run(
        edit.clone(),
        &[
            ("element.add_rect", other),
            ("doc.activate", json!({"doc_id": "doc2"})),
        ],
    );
    assert!(env.ok, "{:?}", env.error);
    assert_eq!((count(&session, "doc1"), count(&session, "doc2")), (2, 1));
    {
        let s = session.lock().unwrap();
        assert_eq!(s.active_doc_id(), Some("doc2"));
        assert_eq!(s.undo_label(Some("doc1")), Some("command.batch"));
        assert!(!s.can_redo(Some("doc1")));
        assert!(s.journal().len() > journal);
    }
    let doc1 = json!({"doc_id": "doc1"});
    assert!(shared(&session, "history.undo", doc1.clone()).ok);
    assert_eq!(count(&session, "doc1"), 1, "one undo step");

    // A label the batch opened; but not when the user opened one with the same id.
    let open = json!([
        {"id": "doc.new", "params": size},
        {"id": "device.status", "params": {}},
    ]);
    assert!(!run(open.clone(), &[("doc.new", size.clone())]).ok);
    assert_eq!(session.lock().unwrap().doc_ids().count(), 3);
    let env = run(open, &[]);
    assert!(env.ok, "{:?}", env.error);
    assert_eq!(session.lock().unwrap().active_doc_id(), Some("doc4"));

    // The user closed the label.
    assert!(shared(&session, "doc.activate", json!({"doc_id": "doc1"})).ok);
    assert!(!run(edit, &[("doc.close", doc1)]).ok);
    assert_eq!(session.lock().unwrap().doc_ids().count(), 3);
}

/// Issue #92: a panic in the driver fails the job instead of killing the worker.
#[test]
fn a_driver_panic_fails_the_job_and_the_queue_goes_on() {
    let mut kit = kit_with_label();
    kit.devices.panic_next_print("index out of bounds");

    // The waited print returns with the failure instead of hanging.
    let e = err(&mut kit.session, "print.submit", json!({}));
    assert_eq!(e.code, ErrorCode::DeviceError);
    assert_eq!(
        e.message,
        "the printer driver panicked: index out of bounds"
    );
    let j = ok(
        &mut kit.session,
        "job.wait",
        json!({"id": "job-1", "timeout_ms": 1000}),
    );
    assert_eq!(state(&j), "failed");
    assert!(j["finished_at"].is_string());
    assert!(!kit.session.jobs().is_busy());

    // The queue serves the next jobs, waited or not.
    let done = ok(&mut kit.session, "print.submit", json!({}));
    assert_eq!(state(&done), "done");
    assert_eq!(done["job_id"], "job-2");
    ok(&mut kit.session, "print.submit", json!({"wait": false}));
    let j = ok(&mut kit.session, "job.wait", json!({"id": "job-3"}));
    assert_eq!(state(&j), "done");
    assert_eq!(kit.devices.prints().len(), 2);
}

/// A driver panic with jobs queued behind it, on a shared session (issue #91): the waiter
/// gets its failed job and the jobs behind it print.
#[test]
fn a_driver_panic_does_not_strand_queued_jobs_or_waiters() {
    let TestKit {
        session, devices, ..
    } = kit_with_label();
    session.jobs().set_paused(true);
    let session = std::sync::Mutex::new(session);
    devices.panic_next_print("boom");
    assert!(shared(&session, "print.submit", json!({"wait": false})).ok);
    assert!(shared(&session, "print.submit", json!({"wait": false})).ok);
    std::thread::scope(|scope| {
        let waiter = scope.spawn(|| {
            shared(
                &session,
                "job.wait",
                json!({"id": "job-1", "timeout_ms": 5000}),
            )
        });
        assert!(shared(&session, "job.resume", json!({})).ok);
        let j = waiter.join().unwrap().result.unwrap();
        assert_eq!(state(&j), "failed");
        assert_eq!(j["error"]["code"], "device_error");
    });
    let j = shared(&session, "job.wait", json!({"id": "job-2"}));
    assert_eq!(state(&j.result.unwrap()), "done");
    assert_eq!(devices.prints().len(), 1);
}

/// A panic on the worker outside the driver call (here: the observer) fails the job it was
/// printing and a new worker takes the rest of the queue.
#[test]
fn a_worker_panic_fails_the_running_job_and_restarts_the_worker() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use labely_core::jobs::{JobInfo, JobState};

    let mut kit = kit_with_label();
    let jobs = kit.session.jobs().clone();
    jobs.set_paused(true);
    let fired = Arc::new(AtomicBool::new(false));
    let once = Arc::clone(&fired);
    jobs.set_observer(Some(Arc::new(move |j: &JobInfo| {
        if j.state == JobState::Printing && !once.swap(true, Ordering::SeqCst) {
            panic!("observer bug");
        }
    })));
    ok(&mut kit.session, "print.submit", json!({"wait": false}));
    ok(&mut kit.session, "print.submit", json!({"wait": false}));
    ok(&mut kit.session, "job.resume", json!({}));

    let j = ok(&mut kit.session, "job.wait", json!({"id": "job-1"}));
    assert_eq!(state(&j), "failed");
    assert_eq!(j["error"]["code"], "internal");
    let j = ok(&mut kit.session, "job.wait", json!({"id": "job-2"}));
    assert_eq!(state(&j), "done");
    assert!(fired.load(Ordering::SeqCst));

    // A later submit finds a working queue.
    let done = ok(&mut kit.session, "print.submit", json!({}));
    assert_eq!(state(&done), "done");
}

/// `print_total` is what a frontend shows before printing: for every form it is the
/// `pages_total` of the job `print.submit` queues, or the error `print.submit` refuses with.
#[test]
fn print_total_matches_the_queued_job() {
    use labely_core::commands::device::{JobPick, print_total};

    let mut kit = kit_with_label();
    let s = &mut kit.session;
    let check = |s: &mut labely_core::Session, pick: JobPick<'_>| {
        let mut p = json!({});
        if let Some(v) = pick.records {
            p["records"] = json!(v);
        }
        if let Some(v) = pick.count {
            p["count"] = json!(v);
        }
        if let Some(v) = pick.copies {
            p["copies"] = json!(v);
        }
        if let Some(v) = pick.copies_column {
            p["copies_column"] = json!(v);
        }
        let doc = s.doc_arc(None).unwrap();
        match print_total(&doc, pick) {
            Ok(total) => {
                let r = ok(s, "print.submit", p);
                let job = ok(s, "job.get", json!({"id": r["job_id"]}));
                assert_eq!(job["pages_total"].as_u64(), Some(total), "{pick:?}");
                Ok(total)
            }
            Err(e) => {
                let got = err(s, "print.submit", p);
                assert_eq!((got.code, &got.message), (e.code, &e.message), "{pick:?}");
                assert_eq!(got.param, e.param, "{pick:?}");
                Err(e.message)
            }
        }
    };
    let pick = JobPick::default;

    // Without data: count times copies.
    assert_eq!(check(s, pick()), Ok(1));
    let p = JobPick {
        count: Some(3),
        copies: Some(2),
        ..pick()
    };
    assert_eq!(check(s, p), Ok(6));
    for p in [
        JobPick {
            count: Some(5001),
            ..pick()
        },
        JobPick {
            copies: Some(1000),
            ..pick()
        },
        JobPick {
            records: Some("1"),
            ..pick()
        },
    ] {
        assert!(check(s, p).is_err(), "{p:?}");
    }

    // With data: the records, times copies or the copies column.
    ok(
        s,
        "data.attach_csv",
        json!({"text": "name,qty,bad\nAda,2,2\nBob,,x\nCy,0,5000\nDee, 3 ,-1\n"}),
    );
    let p = JobPick {
        records: Some("2-"),
        copies: Some(2),
        ..pick()
    };
    assert_eq!(check(s, p), Ok(6));
    let qty = JobPick {
        copies_column: Some("qty"),
        ..pick()
    };
    // An empty cell and 0 skip the record; the column overrides `copies`.
    assert_eq!(check(s, qty), Ok(5));
    let p = JobPick {
        copies: Some(7),
        records: Some("1,2"),
        ..qty
    };
    assert_eq!(check(s, p), Ok(2));
    let p = JobPick {
        records: Some("2,3"),
        ..qty
    };
    assert_eq!(
        check(s, p),
        Err("every selected record has 0 copies; nothing to print".into())
    );
    for records in ["2", "3", "4"] {
        let p = JobPick {
            records: Some(records),
            copies_column: Some("bad"),
            ..pick()
        };
        assert!(check(s, p).unwrap_err().contains("is not 0–999"));
    }
    for p in [
        JobPick {
            copies_column: Some("nope"),
            ..pick()
        },
        JobPick {
            count: Some(2),
            ..pick()
        },
        JobPick {
            records: Some("9"),
            ..pick()
        },
    ] {
        assert!(check(s, p).is_err(), "{p:?}");
    }

    // More than 5000 labels in one job.
    let rows: String = (0..6).map(|_| "999\n").collect();
    ok(
        s,
        "data.attach_csv",
        json!({"text": format!("qty\n{rows}")}),
    );
    assert_eq!(
        check(s, qty),
        Err("the job has 5994 labels; at most 5000 are printed at once".into())
    );
    let p = JobPick {
        records: Some("1-5"),
        ..qty
    };
    assert_eq!(check(s, p), Ok(4995));
}
