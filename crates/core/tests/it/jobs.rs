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
fn scan_and_connect_do_not_hold_the_shared_session() {
    let TestKit {
        session, devices, ..
    } = kit_with_label();
    let session = std::sync::Arc::new(std::sync::Mutex::new(session));
    for (id, params) in [
        ("device.scan", json!({})),
        ("device.connect", json!({"address": FAKE_ADDRESS})),
    ] {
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
        3
    );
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
