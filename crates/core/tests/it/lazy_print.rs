//! Print jobs are rendered in the worker, one page at a time (issue #100).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use labely_core::document::Document;
use labely_core::services::{
    DecodedCode, DeviceError, DeviceHub, DeviceInfo, DeviceStatus, JobControl, ModelInfo,
    PrintPage, PrintReport, PrintRequest, RenderError, RenderOptions, RenderOutput, Renderer,
    Services,
};
use labely_core::{Bitmap1, ErrorCode, Session};
use labely_testkit::{FAKE_ADDRESS, FakeDeviceHub, FakeRenderer};
use serde_json::{Value, json};

use crate::{err, ok};

/// The fake renderer, counting its renders. It fails or panics at the label whose
/// `serial` is set.
#[derive(Debug, Default)]
struct CountingRenderer {
    inner: FakeRenderer,
    renders: AtomicUsize,
    fail_at: Mutex<Option<String>>,
    panic_at: Mutex<Option<String>>,
    /// The date binding of [`CLOCK`] in each render.
    clocks: Mutex<Vec<String>>,
}

/// A date binding that differs from one moment to the next.
const CLOCK: &str = "now:%H:%M:%S%.9f";

impl CountingRenderer {
    fn renders(&self) -> usize {
        self.renders.load(Ordering::SeqCst)
    }
}

impl Renderer for CountingRenderer {
    fn render(&self, doc: &Document, opts: &RenderOptions) -> Result<RenderOutput, RenderError> {
        self.renders.fetch_add(1, Ordering::SeqCst);
        let clock = opts.values.get(CLOCK).cloned();
        self.clocks.lock().unwrap().extend(clock);
        let serial = opts.values.get("serial");
        if serial.is_some() && serial == self.fail_at.lock().unwrap().as_ref() {
            return Err(RenderError::Other("no font".into()));
        }
        if serial.is_some() && serial == self.panic_at.lock().unwrap().as_ref() {
            panic!("glyph cache bug");
        }
        self.inner.render(doc, opts)
    }
    fn decode_codes(&self, bitmap: &Bitmap1) -> Vec<DecodedCode> {
        self.inner.decode_codes(bitmap)
    }
    fn to_png(&self, bitmap: &Bitmap1) -> Result<Vec<u8>, RenderError> {
        self.inner.to_png(bitmap)
    }
}

/// A printer that takes a page only when the test lets it, as a driver does: one page at
/// a time, the one before it dropped, none after a cancel.
#[derive(Debug, Default)]
struct StepHub {
    inner: FakeDeviceHub,
    /// Pages the printer may take.
    allowed: AtomicUsize,
    /// Pages it has taken.
    taken: AtomicUsize,
    /// Black dots of each page taken.
    black: Mutex<Vec<u64>>,
    /// Every page taken, to see which are still in memory.
    pages: Mutex<Vec<Weak<PrintPage>>>,
    /// Most pages alive at once.
    peak: AtomicUsize,
    open: AtomicBool,
}

impl StepHub {
    fn allow(&self, pages: usize) {
        self.allowed.store(pages, Ordering::SeqCst);
    }

    fn open(&self) {
        self.open.store(true, Ordering::SeqCst);
    }

    fn taken(&self) -> usize {
        self.taken.load(Ordering::SeqCst)
    }

    fn wait_taken(&self, pages: usize) {
        wait_for(|| self.taken() >= pages, "the printer took its pages");
    }
}

fn wait_for(done: impl Fn() -> bool, what: &str) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < until, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl DeviceHub for StepHub {
    fn models(&self) -> Vec<ModelInfo> {
        self.inner.models()
    }
    fn scan(&self, timeout_ms: u64) -> Result<Vec<DeviceInfo>, DeviceError> {
        self.inner.scan(timeout_ms)
    }
    fn connected(&self) -> Vec<DeviceInfo> {
        self.inner.connected()
    }
    fn connect(&self, address: &str) -> Result<DeviceInfo, DeviceError> {
        self.inner.connect(address)
    }
    fn disconnect(&self, address: &str) -> Result<(), DeviceError> {
        self.inner.disconnect(address)
    }
    fn status(&self, address: &str) -> Result<DeviceStatus, DeviceError> {
        self.inner.status(address)
    }
    fn print(
        &self,
        _: &str,
        job: PrintRequest,
        control: &JobControl,
    ) -> Result<PrintReport, DeviceError> {
        let count = job.pages.count();
        let total = count as u32 * u32::from(job.copies);
        control.set_progress(0, total);
        for index in 0..count {
            while !self.open.load(Ordering::SeqCst)
                && self.allowed.load(Ordering::SeqCst) <= index
                && !control.is_cancelled()
            {
                std::thread::sleep(Duration::from_millis(1));
            }
            if control.is_cancelled() {
                return Err(DeviceError::Cancelled);
            }
            let page = job.pages.page(index)?;
            let mut pages = self.pages.lock().unwrap();
            pages.push(Arc::downgrade(&page));
            // A page handed out again for a copy is the same page in memory.
            let alive: std::collections::BTreeSet<_> = pages
                .iter()
                .filter(|p| p.strong_count() > 0)
                .map(Weak::as_ptr)
                .collect();
            let alive = alive.len();
            self.peak.fetch_max(alive, Ordering::SeqCst);
            self.black.lock().unwrap().push(page.bitmap.count_black());
            drop(page);
            self.taken.fetch_add(1, Ordering::SeqCst);
            control.set_progress((index as u32 + 1) * u32::from(job.copies), total);
        }
        Ok(PrintReport {
            pages_printed: total,
            duration_ms: 0,
        })
    }
}

struct Kit {
    session: Session,
    renderer: Arc<CountingRenderer>,
    hub: Arc<StepHub>,
}

/// A session with a one-rect label that prints its serial, connected to the step printer.
fn kit() -> Kit {
    let renderer = Arc::new(CountingRenderer::default());
    let hub = Arc::new(StepHub::default());
    let mut session = Session::new(Services {
        renderer: renderer.clone(),
        devices: hub.clone(),
    });
    let s = &mut session;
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
    ok(s, "data.set_serial", json!({"start": 1}));
    ok(s, "device.connect", json!({"address": FAKE_ADDRESS}));
    Kit {
        session,
        renderer,
        hub,
    }
}

fn wait(s: &mut Session, id: &str) -> Value {
    ok(s, "job.wait", json!({"id": id, "timeout_ms": 20_000}))
}

#[test]
fn submit_renders_one_page_and_the_printer_pulls_the_rest_one_at_a_time() {
    let mut k = kit();
    let r = ok(
        &mut k.session,
        "print.submit",
        json!({"count": 300, "wait": false}),
    );
    // Submit came back with one page rendered, not 300.
    assert_eq!(
        (r["labels"].as_u64(), r["job_id"].as_str()),
        (Some(300), Some("job-1"))
    );
    assert_eq!(k.renderer.renders(), 1);

    // Each page is rendered when the printer asks for it, never ahead.
    for pages in [1, 2, 7, 40] {
        k.hub.allow(pages);
        k.hub.wait_taken(pages);
        assert_eq!(k.renderer.renders(), pages);
        let j = ok(&mut k.session, "job.get", json!({"id": "job-1"}));
        assert_eq!(
            (j["state"].as_str(), j["pages_total"].as_u64()),
            (Some("printing"), Some(300))
        );
    }
    k.hub.open();
    let j = wait(&mut k.session, "job-1");
    assert_eq!(
        (j["state"].as_str(), j["pages_done"].as_u64()),
        (Some("done"), Some(300))
    );
    assert_eq!((k.renderer.renders(), k.hub.taken()), (300, 300));
    // The job never held more than the page being sent.
    assert_eq!(k.hub.peak.load(Ordering::SeqCst), 1);
    assert!(
        k.hub
            .pages
            .lock()
            .unwrap()
            .iter()
            .all(|p| p.strong_count() == 0)
    );
}

/// Issue #285: as the labels of a print job do.
#[test]
fn the_labels_of_a_pdf_export_show_one_time() {
    let mut k = kit();
    ok(
        &mut k.session,
        "element.add_text",
        json!({"x_mm": 1, "y_mm": 8, "width_mm": 30, "height_mm": 5,
               "text": format!("{{{{{CLOCK}}}}}")}),
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.pdf");
    ok(
        &mut k.session,
        "export.pdf",
        json!({"path": path, "count": 20}),
    );
    let clocks = k.renderer.clocks.lock().unwrap().clone();
    assert_eq!(clocks.len(), 20);
    assert!(clocks.iter().all(|c| *c == clocks[0]), "{clocks:?}");
}

#[test]
fn copies_of_a_record_are_one_render_handed_out_again() {
    let mut k = kit();
    k.hub.open();
    ok(
        &mut k.session,
        "data.attach_csv",
        json!({"text": "name,qty\nAda,3\nBob,0\nCy,2\n"}),
    );
    let r = ok(
        &mut k.session,
        "print.submit",
        json!({"copies_column": "qty"}),
    );
    assert_eq!(
        (r["labels"].as_u64(), r["pages_printed"].as_u64()),
        (Some(2), Some(5))
    );
    assert_eq!((k.hub.taken(), k.renderer.renders()), (5, 2));
    assert_eq!(k.hub.peak.load(Ordering::SeqCst), 1);
}

#[test]
fn a_serial_restarting_per_record_renders_every_copy() {
    let mut k = kit();
    k.hub.open();
    ok(
        &mut k.session,
        "data.set_serial",
        json!({"restart": "record"}),
    );
    ok(
        &mut k.session,
        "data.attach_csv",
        json!({"text": "name,qty\nAda,3\nBob,0\nCy,2\n"}),
    );
    let r = ok(
        &mut k.session,
        "print.submit",
        json!({"copies_column": "qty"}),
    );
    // Each copy shows its own number, so each is a label of its own.
    assert_eq!(
        (
            r["labels"].as_u64(),
            r["pages_printed"].as_u64(),
            r["copies"].as_u64()
        ),
        (Some(5), Some(5), Some(1))
    );
    assert_eq!((k.hub.taken(), k.renderer.renders()), (5, 5));
    assert_eq!(k.hub.peak.load(Ordering::SeqCst), 1);
}

#[test]
fn an_edit_after_submit_does_not_change_the_job() {
    let mut k = kit();
    ok(
        &mut k.session,
        "print.submit",
        json!({"count": 4, "wait": false}),
    );
    k.hub.allow(1);
    k.hub.wait_taken(1);
    // A second rect, and the label renamed, while three pages are still to render.
    ok(
        &mut k.session,
        "element.add_rect",
        json!({"x_mm": 20, "y_mm": 1, "width_mm": 10, "height_mm": 10}),
    );
    k.hub.open();
    let j = wait(&mut k.session, "job-1");
    assert_eq!(j["state"], "done");
    let black = k.hub.black.lock().unwrap().clone();
    assert_eq!(black.len(), 4);
    assert!(black.iter().all(|b| *b == black[0]), "{black:?}");

    // The next job prints the edited label.
    ok(&mut k.session, "print.submit", json!({}));
    let black = k.hub.black.lock().unwrap().clone();
    assert!(black[4] > black[0], "{black:?}");
}

#[test]
fn cancel_mid_batch_stops_rendering() {
    let mut k = kit();
    ok(
        &mut k.session,
        "print.submit",
        json!({"count": 50, "wait": false}),
    );
    k.hub.allow(3);
    k.hub.wait_taken(3);
    ok(&mut k.session, "job.cancel", json!({"id": "job-1"}));
    let j = wait(&mut k.session, "job-1");
    assert_eq!(
        (j["state"].as_str(), j["pages_done"].as_u64()),
        (Some("cancelled"), Some(3))
    );
    assert_eq!(j["error"]["code"], "cancelled");
    assert_eq!((k.renderer.renders(), k.hub.taken()), (3, 3));

    // The queue goes on.
    k.hub.open();
    let r = ok(&mut k.session, "print.submit", json!({"count": 2}));
    assert_eq!(
        (r["state"].as_str(), r["pages_printed"].as_u64()),
        (Some("done"), Some(2))
    );
}

#[test]
fn a_page_that_fails_to_render_fails_the_job() {
    let mut k = kit();
    k.hub.open();
    *k.renderer.fail_at.lock().unwrap() = Some("3".into());
    let e = err(&mut k.session, "print.submit", json!({"count": 5}));
    assert_eq!(e.code, ErrorCode::DeviceError);
    assert_eq!(e.message, "cannot render page 0 of label 3: no font");
    let j = wait(&mut k.session, "job-1");
    assert_eq!(
        (j["state"].as_str(), j["pages_done"].as_u64()),
        (Some("failed"), Some(2))
    );
    assert_eq!(j["error"]["message"], e.message);
    // Nothing after the failed page was rendered.
    assert_eq!((k.renderer.renders(), k.hub.taken()), (3, 2));

    // A renderer that panics fails its job the same way, and the worker goes on.
    *k.renderer.fail_at.lock().unwrap() = None;
    *k.renderer.panic_at.lock().unwrap() = Some("2".into());
    let e = err(&mut k.session, "print.submit", json!({"count": 3}));
    assert_eq!(e.code, ErrorCode::DeviceError);
    assert_eq!(
        e.message,
        "cannot render page 1 of the job: the renderer panicked: glyph cache bug"
    );
    assert_eq!(wait(&mut k.session, "job-2")["state"], "failed");
    *k.renderer.panic_at.lock().unwrap() = None;
    let r = ok(&mut k.session, "print.submit", json!({"count": 3}));
    assert_eq!(
        (r["state"].as_str(), r["pages_printed"].as_u64()),
        (Some("done"), Some(3))
    );
}

#[test]
fn a_label_that_cannot_be_rendered_at_all_is_refused_at_submit() {
    let mut k = kit();
    k.hub.open();
    *k.renderer.fail_at.lock().unwrap() = Some("1".into());
    for params in [json!({"count": 5}), json!({"count": 5, "wait": false})] {
        let e = err(&mut k.session, "print.submit", params);
        assert_eq!(e.code, ErrorCode::BadParams);
        assert_eq!(e.message, "cannot render page 0 of label 1: no font");
    }
    let jobs = ok(&mut k.session, "job.list", json!({}));
    assert_eq!(jobs["jobs"].as_array().map(Vec::len), Some(0));
}
