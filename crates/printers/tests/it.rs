//! Driver ↔ simulator integration tests (no hardware).

use labely_core::document::MediaType;
use std::sync::Arc;

use labely_core::services::{
    CutMode, DeviceError, DeviceHub, JobControl, MemoryPages, PagePlanes, PrintRequest,
};
use labely_core::{Bitmap1, Gray4};
use labely_printers::Hub;
use labely_printers::driver::{Driver, prepare_for_head, prepare_gray_for_head};
use labely_printers::niimbot::NiimbotDriver;
use labely_printers::registry::{PrintDirection, Registry};
use labely_printers::sim::{SimConfig, Simulator};

fn test_label() -> Bitmap1 {
    // 50 x 30 mm at 300 dpi, with a border and a diagonal.
    let (w, h) = (591, 354);
    let mut b = Bitmap1::new(w, h);
    for x in 0..w {
        b.set(x, 0, true);
        b.set(x, h - 1, true);
    }
    for y in 0..h {
        b.set(10, y, true);
        b.set(y + 100, y, true);
    }
    b
}

#[test]
fn b21_pro_job_roundtrips_through_simulator() {
    let (sim, transport) = Simulator::start(SimConfig::b21_pro());
    let mut drv = NiimbotDriver::new(Box::new(transport));
    let id = drv.connect().unwrap();
    assert_eq!(id.model.as_ref().unwrap().id, "niimbot.b21_pro");
    assert_eq!(id.protocol, Some(4));

    let st = drv.status().unwrap();
    assert_eq!(st.battery_percent, Some(100));
    assert_eq!(st.paper.as_ref().unwrap().barcode, "6972842743589");
    assert_eq!(st.paper.as_ref().unwrap().media, Some(MediaType::Gap));

    let label = test_label();
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![label.clone()], PagePlanes::None)),
        copies: 2,
        density: 4,
        media: MediaType::Gap,
        cut: None,
    };
    let control = JobControl::new();
    let report = drv.print(&job, &control).unwrap();
    assert_eq!(report.pages_printed, 2);

    let log = sim.log();
    assert_eq!(log.density, Some(4));
    assert_eq!(log.label_type, Some(1));
    assert_eq!(log.print_start_len, Some(9));
    assert_eq!(log.page_size_len, Some(13));
    assert_eq!(log.pages.len(), 1);
    let model = Registry::builtin().by_id("niimbot.b21_pro").unwrap();
    let expected = prepare_for_head(&label, model);
    assert_eq!(
        log.pages[0].0, expected,
        "simulator reassembled the exact raster"
    );
    assert_eq!(log.pages[0].1, 2);
    assert_eq!(control.progress(), (2, 2));
}

#[test]
fn cancelled_job_sends_no_page() {
    let (sim, transport) = Simulator::start(SimConfig::b21_pro());
    let mut drv = NiimbotDriver::new(Box::new(transport));
    drv.connect().unwrap();
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![test_label()], PagePlanes::None)),
        copies: 1,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    };
    let control = JobControl::new();
    control.cancel();
    let err = drv.print(&job, &control).unwrap_err();
    assert_eq!(err, DeviceError::Cancelled);
    assert!(sim.log().pages.is_empty());
}

#[test]
fn hub_fake_printer_options() {
    let dir = tempfile::tempdir().unwrap();
    let hub = Hub::new();
    let bad = format!("fake:{}?colour=red", dir.path().display());
    assert!(
        hub.connect(&bad)
            .unwrap_err()
            .to_string()
            .contains("unknown option")
    );
    let addr = format!(
        "fake:{}?model=niimbot.b21_pro&delay_ms=1",
        dir.path().display()
    );
    assert_eq!(
        hub.connect(&addr).unwrap().model.unwrap().id,
        "niimbot.b21_pro"
    );
}

#[test]
fn printer_error_is_reported() {
    let mut cfg = SimConfig::b21_pro();
    cfg.fail_page_end = Some(1);
    let (_sim, transport) = Simulator::start(cfg);
    let mut drv = NiimbotDriver::new(Box::new(transport));
    drv.connect().unwrap();
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(
            vec![Bitmap1::new(64, 8)],
            PagePlanes::None,
        )),
        copies: 1,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    };
    let err = drv.print(&job, &JobControl::new()).unwrap_err();
    assert!(err.to_string().contains("CoverOpen"), "{err}");
}

fn small_job() -> PrintRequest {
    PrintRequest {
        pages: Arc::new(MemoryPages::new(
            vec![Bitmap1::new(64, 8)],
            PagePlanes::None,
        )),
        copies: 1,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    }
}

/// The two commands the simulator received after the first PrintEnd.
fn after_first_print_end(commands: &[u8]) -> Vec<u8> {
    let after = commands.iter().skip_while(|c| **c != 0xF3).skip(1);
    after.take(2).copied().collect()
}

// The B21 Pro drops the first packet after PrintEnd (protocol.md §11). The cleanup after a
// failed or cancelled job ends with PrintEnd too, so it must absorb that drop itself.

#[test]
fn print_after_a_failed_job_gets_its_first_reply() {
    let mut cfg = SimConfig::b21_pro();
    cfg.fail_page_end = Some(1);
    let (sim, transport) = Simulator::start(cfg);
    let mut drv = NiimbotDriver::new(Box::new(transport));
    drv.connect().unwrap();
    let err = drv.print(&small_job(), &JobControl::new()).unwrap_err();
    assert!(err.to_string().contains("CoverOpen"), "{err}");

    sim.set_fail_page_end(None);
    let report = drv.print(&small_job(), &JobControl::new()).unwrap();
    assert_eq!(report.pages_printed, 1);
    let log = sim.log();
    assert_eq!(log.pages.len(), 1);
    // Cleanup is PrintEnd and the one-way heartbeat; the next job starts with SetLabelType.
    assert_eq!(after_first_print_end(&log.commands), [0xDC, 0x23]);
}

#[test]
fn print_after_a_cancelled_job_gets_its_first_reply() {
    let (sim, transport) = Simulator::start(SimConfig::b21_pro());
    let mut drv = NiimbotDriver::new(Box::new(transport));
    drv.connect().unwrap();
    let control = JobControl::new();
    control.cancel();
    let err = drv.print(&small_job(), &control).unwrap_err();
    assert_eq!(err, DeviceError::Cancelled);

    // The status request is the first command after the cleanup.
    assert_eq!(drv.status().unwrap().battery_percent, Some(100));
    // Cleanup is PrintEnd and the one-way heartbeat; the status heartbeat comes after it.
    assert_eq!(after_first_print_end(&sim.log().commands), [0xDC, 0xDC]);
    let report = drv.print(&small_job(), &JobControl::new()).unwrap();
    assert_eq!(report.pages_printed, 1);
    assert_eq!(sim.log().pages.len(), 1);
}

// The B21 answers PrintEnd with false while it prints (protocol.md §5.4), and the driver
// keeps asking. A cancel must end that wait at the next poll, not when the printer is done.
#[test]
fn cancel_ends_the_wait_for_a_busy_print_end() {
    let registry = Registry::builtin();
    let model = registry.by_id("niimbot.b21").unwrap();
    assert_eq!(model.task, "b21_v1");
    let mut cfg = SimConfig::for_model(model);
    cfg.print_end_busy = u16::MAX;
    let (sim, mut drv) = connect_sim(cfg);
    let control = JobControl::new();
    let started = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            // Cancel once the driver is polling PrintEnd, not at a page boundary before it.
            while !sim.log().commands.contains(&0xF3) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            control.cancel();
        });
        drv.print(&small_job(), &control)
    });
    assert_eq!(result.unwrap_err(), DeviceError::Cancelled);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let log = sim.log();
    assert_eq!(log.pages.len(), 1);
    // One busy poll, and the PrintEnd of the cleanup (protocol.md §5.1).
    assert_eq!(log.commands.iter().filter(|c| **c == 0xF3).count(), 2);
}

// ---- Error paths of a job, on the simulator's knobs (issue #102; protocol.md §5.4) ----

/// Wait until the simulator has received `count` requests with command `cmd`.
fn wait_for_commands(sim: &Simulator, cmd: u8, count: usize) {
    while sim.log().commands.iter().filter(|c| **c == cmd).count() < count {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

// An error in place of the PageEnd reply of page 2 (protocol.md §1, §13): the job stops
// there, the cleanup leaves the printer idle and the next job prints.
#[test]
fn an_error_at_a_later_page_stops_the_job_there() {
    let mut cfg = SimConfig::b21_pro();
    cfg.fail_page_end = Some(2);
    cfg.fail_page = 2;
    let (sim, mut drv) = connect_sim(cfg);
    let (pages, job) = Watched::job(3, None, None);
    let control = JobControl::new();
    let err = drv.print(&job, &control).unwrap_err();
    assert!(
        matches!(&err, DeviceError::Printer { message, .. } if message == "NoPaper"),
        "{err:?}"
    );
    // Page 1 came out, page 2 was refused and page 3 never asked for.
    assert_eq!((pages.asked(), sim.log().pages.len()), (vec![0, 1], 1));
    assert_eq!(control.progress().1, 3);

    // A one-page job does not reach the failing page.
    let report = drv.print(&small_job(), &JobControl::new()).unwrap();
    assert_eq!(report.pages_printed, 1);
    let log = sim.log();
    assert_eq!(log.pages.len(), 2);
    // Cleanup is PrintEnd and the one-way heartbeat; the next job starts with SetLabelType.
    assert_eq!(after_first_print_end(&log.commands), [0xDC, 0x23]);
}

// The reply to the one-way PrintStatus at the start of a D110M_V4 page is checked for its
// error byte (protocol.md §5.4): the job stops at that page with the printer's error, not
// after every page is sent.
#[test]
fn an_error_in_the_print_status_of_a_page_stops_the_job_there() {
    let mut cfg = SimConfig::b21_pro();
    // From the first printed page on: the PrintStatus that starts page 2 answers with it.
    cfg.status_error = Some((1, 7));
    let (sim, mut drv) = connect_sim(cfg);
    let (pages, job) = Watched::job(3, None, None);
    let control = JobControl::new();
    let err = drv.print(&job, &control).unwrap_err();
    assert!(
        matches!(&err, DeviceError::Printer { message, .. } if message == "Overheat"),
        "{err:?}"
    );
    // Page 1 came out, page 2 stopped before its rows and page 3 was never asked for.
    assert_eq!((pages.asked(), sim.log().pages.len()), (vec![0, 1], 1));

    // The cleanup left the printer ready for the next command.
    assert_eq!(drv.status().unwrap().battery_percent, Some(100));
    // After the PageEnd of page 1: the PrintStatus of page 2 and its SetPageSize, with no
    // rows and no PageEnd, then the cleanup (PrintEnd and the one-way heartbeat) and the
    // heartbeat and RFID read of the status.
    let log = sim.log();
    let last_page_end = log.commands.iter().rposition(|c| *c == 0xE3).unwrap();
    assert_eq!(
        log.commands[last_page_end + 1..],
        [0xA3, 0x13, 0xF3, 0xDC, 0xDC, 0x1A]
    );
}

// The error byte of the 10-byte PrintStatus reply (protocol.md §2, A3 row) ends the wait
// for the pages, and the cleanup leaves the printer ready for the next command.
#[test]
fn an_error_in_the_print_status_ends_the_wait() {
    let mut cfg = SimConfig::b21_pro();
    cfg.status_error = Some((1, 7));
    let (sim, mut drv) = connect_sim(cfg);
    let started = std::time::Instant::now();
    let err = drv.print(&small_job(), &JobControl::new()).unwrap_err();
    assert!(
        matches!(&err, DeviceError::Printer { message, .. } if message == "Overheat"),
        "{err:?}"
    );
    // Not the stall time-out.
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(sim.log().pages.len(), 1);

    assert_eq!(drv.status().unwrap().battery_percent, Some(100));
    // Cleanup is PrintEnd and the one-way heartbeat; the status heartbeat comes after it.
    assert_eq!(after_first_print_end(&sim.log().commands), [0xDC, 0xDC]);
}

// A cancel while the driver polls PrintStatus for a page that is still printing
// (protocol.md §5.4): the wait ends at the next poll and the printer is left idle.
#[test]
fn cancel_ends_the_wait_for_the_pages() {
    let mut cfg = SimConfig::b21_pro();
    // The page never finishes within the test.
    cfg.page_polls = u16::MAX;
    let (sim, mut drv) = connect_sim(cfg);
    let control = JobControl::new();
    let started = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            // The first PrintStatus is the one-way packet before the page; the second is
            // a poll after its PageEnd.
            wait_for_commands(&sim, 0xA3, 2);
            control.cancel();
        });
        drv.print(&small_job(), &control)
    });
    assert_eq!(result.unwrap_err(), DeviceError::Cancelled);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let log = sim.log();
    // The page was sent whole before the cancel; the cleanup sends one PrintEnd.
    assert_eq!(log.pages.len(), 1);
    assert_eq!(log.commands.iter().filter(|c| **c == 0xF3).count(), 1);
    assert_eq!(drv.status().unwrap().battery_percent, Some(100));
    // Cleanup is PrintEnd and the one-way heartbeat; the status heartbeat comes after it.
    assert_eq!(after_first_print_end(&sim.log().commands), [0xDC, 0xDC]);
}

// A link that drops in the middle of a job is reported as such, at once: the cleanup cannot
// reach the printer and does not wait for it.
#[test]
fn a_link_that_drops_during_a_job_is_reported_as_disconnected() {
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    // SetLabelType, SetDensity, PrintStart, the one-way PrintStatus and SetPageSize.
    sim.set_drop_after(Some(5));
    let started = std::time::Instant::now();
    let control = JobControl::new();
    let err = drv.print(&small_job(), &control).unwrap_err();
    assert_eq!(err, DeviceError::Disconnected);
    assert!(control.page_started());
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    let log = sim.log();
    assert!(log.pages.is_empty());
    assert_eq!(log.commands.last(), Some(&0x13));
    assert!(
        !log.commands.contains(&0xF3),
        "nothing arrives after the drop"
    );
    assert_eq!(drv.status().unwrap_err(), DeviceError::Disconnected);
}

// Only a job that never came to its first page can be sent again (ADR-0051).
#[test]
fn a_link_that_drops_before_the_first_page_has_started_none() {
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    // SetLabelType and SetDensity.
    sim.set_drop_after(Some(2));
    let control = JobControl::new();
    let err = drv.print(&small_job(), &control).unwrap_err();
    assert_eq!(err, DeviceError::Disconnected);
    assert!(!control.page_started());
}

#[test]
fn a_stream_printer_found_disconnected_has_started_no_page() {
    let label = Bitmap1::new(64, 8);
    for model in Registry::builtin().models() {
        let Some((sim, mut drv)) = try_connect_stream(&model.id) else {
            continue;
        };
        let control = JobControl::new();
        drv.print(&stream_job(&label, 1, 3), &control).unwrap();
        assert!(control.page_started(), "{}", model.id);

        // The L11 has no status request that would find this out.
        let sent = sim.bytes().len();
        drv.close();
        let control = JobControl::new();
        let err = drv.print(&stream_job(&label, 1, 3), &control).unwrap_err();
        assert_eq!(err, DeviceError::Disconnected, "{}", model.id);
        assert!(!control.page_started(), "{}", model.id);
        assert_eq!(sim.bytes().len(), sent, "{}", model.id);
    }
}

/// Issue #270: the RFID part of a status is optional, a dropped link is not.
#[test]
fn a_link_that_drops_during_a_status_is_reported_as_disconnected() {
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    // The heartbeat is answered; the RFID request finds the link down.
    sim.set_drop_after(Some(1));
    assert_eq!(drv.status().unwrap_err(), DeviceError::Disconnected);
}

#[test]
fn a_link_that_drops_during_the_handshake_fails_the_connect() {
    let mut cfg = SimConfig::b21_pro();
    // Connect and the status data; the model id request finds the link down.
    cfg.drop_after = Some(2);
    let (sim, transport) = Simulator::start(cfg);
    let mut drv = NiimbotDriver::new(Box::new(transport));
    assert_eq!(drv.connect().unwrap_err(), DeviceError::Disconnected);
    assert_eq!(sim.log().commands, [0xC1, 0xA5]);
}

// The same through the hub and the native BLE path: the job fails as disconnected and the
// hub drops the connection, so the printer can be connected again (issue #73).
#[test]
fn hub_evicts_a_connection_whose_link_dropped_during_a_job() {
    use labely_printers::sim::SimBleHost;
    let host = std::sync::Arc::new(SimBleHost::b21_pro());
    let hub = Hub::new().with_native_ble(host.clone());
    let address = "ble:SIM-B21";
    hub.connect(address).unwrap();
    // No two rows alike: with the BLE packet gap the page takes about a second to send.
    let mut page = Bitmap1::new(96, 96);
    for i in 0..96 {
        page.set(i, i, true);
    }
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![page], PagePlanes::None)),
        ..small_job()
    };
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            // Drop the link once the rows are on their way.
            while !host.log().is_some_and(|l| l.commands.contains(&0x85)) {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            host.drop_link();
        });
        hub.print(address, job, &JobControl::new())
    });
    assert_eq!(result.unwrap_err(), DeviceError::Disconnected);
    assert!(hub.connected().is_empty());
    assert!(host.log().unwrap().pages.is_empty());
    assert!(hub.connect(address).unwrap().connected);
    assert_eq!(host.links_opened(), 2);
    hub.status(address).unwrap();
    hub.disconnect(address).unwrap();
}

fn one_page() -> PrintRequest {
    PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![test_label()], PagePlanes::None)),
        copies: 1,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    }
}

#[test]
fn hub_fake_printer_writes_png() {
    let dir = tempfile::tempdir().unwrap();
    let hub = Hub::new();
    let addr = format!("fake:{}", dir.path().display());
    let info = hub.connect(&addr).unwrap();
    assert_eq!(info.model.unwrap().dpi, 300);
    hub.print(&addr, one_page(), &JobControl::new()).unwrap();
    let png = dir.path().join("job-0001/page-01.png");
    assert!(png.exists());
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("job-0001/job.json")).unwrap())
            .unwrap();
    assert_eq!(meta["pages"][0]["width_dots"], 584);
}

/// A later run numbers on instead of writing into the folders of an earlier one.
#[test]
fn hub_fake_printer_keeps_earlier_output() {
    let dir = tempfile::tempdir().unwrap();
    let addr = format!("fake:{}", dir.path().display());
    for n in 1..=2 {
        let hub = Hub::new();
        hub.connect(&addr).unwrap();
        hub.print(&addr, one_page(), &JobControl::new()).unwrap();
        hub.calibrate(&addr, MediaType::Gap).unwrap();
        for file in ["page-01.png", "job.json"] {
            assert!(dir.path().join(format!("job-000{n}")).join(file).is_file());
        }
        assert!(dir.path().join(format!("calibrate-000{n}.json")).is_file());
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 4);
}

/// Links in place of its output lead nowhere, but `fake:<dir>` may be one itself (#346).
#[cfg(unix)]
#[test]
fn hub_fake_printer_does_not_write_through_links() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let (spool, outside) = (at("spool"), at("outside"));
    std::fs::create_dir(&spool).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("victim"), "victim").unwrap();
    symlink(&spool, at("link")).unwrap();
    symlink(&outside, spool.join("job-0001")).unwrap();
    symlink(outside.join("gone"), spool.join("job-0002")).unwrap();
    symlink(outside.join("victim"), spool.join("calibrate-0001.json")).unwrap();
    symlink(outside.join("gone"), spool.join("calibrate-0002.json")).unwrap();

    let hub = Hub::new();
    let addr = format!("fake:{}", at("link").display());
    hub.connect(&addr).unwrap();
    let run = || {
        let print = hub.print(&addr, one_page(), &JobControl::new());
        (print.is_ok(), hub.calibrate(&addr, MediaType::Gap).is_ok())
    };
    assert_eq!(run(), (false, false));
    assert_eq!(run(), (false, false));
    assert_eq!(run(), (true, true));
    assert!(spool.join("job-0003/page-01.png").is_file());
    assert!(spool.join("calibrate-0003.json").is_file());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
    assert_eq!(std::fs::read(outside.join("victim")).unwrap(), b"victim");
}

#[test]
fn hub_sim_and_errors() {
    let hub = Hub::new();
    let info = hub.connect("sim:niimbot.b21_pro").unwrap();
    assert!(info.connected);
    // Read at connect, as a B21 Pro reports them.
    assert_eq!(info.firmware.as_deref(), Some("3.12"));
    assert_eq!(info.hardware.as_deref(), Some("3.01"));
    assert_eq!(info.serial.as_deref(), Some("SIM0000001"));
    assert_eq!(hub.connected().len(), 1);
    assert_eq!(hub.connected()[0].firmware.as_deref(), Some("3.12"));
    assert!(hub.status("sim:niimbot.b21_pro").unwrap().paper.is_some());
    hub.disconnect("sim:niimbot.b21_pro").unwrap();
    assert!(hub.connect("nope:x").is_err());
    assert!(hub.connect("fake:/tmp/x?model=does.not.exist").is_err());
}

#[test]
fn hub_stays_responsive_while_printing() {
    let dir = tempfile::tempdir().unwrap();
    let hub = std::sync::Arc::new(Hub::new());
    let addr = format!("fake:{}?delay_ms=300", dir.path().display());
    hub.connect(&addr).unwrap();
    let control = std::sync::Arc::new(JobControl::new());
    let worker = {
        let (hub, addr, control) = (hub.clone(), addr.clone(), control.clone());
        std::thread::spawn(move || {
            let job = PrintRequest {
                pages: Arc::new(MemoryPages::new(
                    vec![test_label(), test_label()],
                    PagePlanes::None,
                )),
                copies: 1,
                density: 3,
                media: MediaType::Gap,
                cut: None,
            };
            hub.print(&addr, job, &control)
        })
    };
    while control.progress().1 == 0 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    // Listing never waits; status and disconnect report busy instead of blocking.
    assert_eq!(hub.connected().len(), 1);
    let busy = hub.status(&addr).unwrap_err();
    assert!(busy.to_string().contains("busy printing"), "{busy}");
    assert!(hub.disconnect(&addr).is_err());
    control.cancel();
    assert_eq!(worker.join().unwrap().unwrap_err(), DeviceError::Cancelled);
    assert!(hub.status(&addr).is_ok());
    hub.disconnect(&addr).unwrap();
}

#[test]
fn settings_and_calibration_through_simulator() {
    use labely_core::services::DeviceSettings;
    let (sim, transport) = Simulator::start(SimConfig::b21_pro());
    let mut drv = NiimbotDriver::new(Box::new(transport));
    drv.connect().unwrap();

    let s = drv.settings().unwrap();
    assert_eq!(s.auto_off_level, Some(2));
    assert_eq!(s.sound_power, Some(true));
    assert_eq!(s.sound_bluetooth, Some(true));

    drv.set_settings(&DeviceSettings {
        auto_off_level: Some(4),
        sound_power: Some(false),
        sound_bluetooth: None,
    })
    .unwrap();
    let s = drv.settings().unwrap();
    assert_eq!(s.auto_off_level, Some(4));
    assert_eq!(s.sound_power, Some(false));
    assert_eq!(s.sound_bluetooth, Some(true));

    let bad = drv.set_settings(&DeviceSettings {
        auto_off_level: Some(9),
        ..DeviceSettings::default()
    });
    assert!(bad.is_err());

    drv.calibrate(MediaType::BlackMark).unwrap();
    assert_eq!(sim.log().calibrations, vec![2]);
}

// protocol.md §9: for a type 4 heartbeat request Labely accepts D9 or the type 1 reply DD.
#[test]
fn status_accepts_the_type_1_reply_to_a_type_4_heartbeat() {
    let (sim, transport) = Simulator::start(SimConfig {
        heartbeat_adv2_as_adv1: true,
        ..SimConfig::b21_pro()
    });
    let mut drv = NiimbotDriver::new(Box::new(transport));
    drv.connect().unwrap();
    // Protocol 4: the request is type 4, and the simulator's DD reply has 13 bytes.
    let st = drv.status().unwrap();
    assert_eq!(st.battery_percent, Some(100));
    assert_eq!(st.lid_closed, Some(true));
    assert_eq!(st.paper_present, Some(true));
    assert_eq!(st.paper.unwrap().barcode, "6972842743589");
    assert_eq!(sim.log().commands.last(), Some(&0x1A));
}

#[test]
fn status_still_takes_the_type_4_reply() {
    let (_sim, transport) = Simulator::start(SimConfig::b21_pro());
    let mut drv = NiimbotDriver::new(Box::new(transport));
    drv.connect().unwrap();
    // The simulator's D9 reply: battery level 4, lid closed, paper present.
    let st = drv.status().unwrap();
    assert_eq!(st.battery_percent, Some(100));
    assert_eq!(st.lid_closed, Some(true));
}

// protocol.md §1: both sounds answer with 0x68, and byte 1 is taken to say which one. The
// simulator sends, before each reply, a reply for the other sound with the opposite state.
#[test]
fn a_stale_sound_reply_is_not_read_as_the_other_sound() {
    use labely_core::services::DeviceSettings;
    let (_sim, transport) = Simulator::start(SimConfig {
        stale_sound_reply: true,
        ..SimConfig::b21_pro()
    });
    let mut drv = NiimbotDriver::new(Box::new(transport));
    drv.connect().unwrap();

    let s = drv.settings().unwrap();
    assert_eq!(s.sound_power, Some(true));
    assert_eq!(s.sound_bluetooth, Some(true));

    // The reply to a set is matched by kind too, and the settings stay apart.
    drv.set_settings(&DeviceSettings {
        auto_off_level: None,
        sound_power: Some(false),
        sound_bluetooth: Some(true),
    })
    .unwrap();
    let s = drv.settings().unwrap();
    assert_eq!(s.sound_power, Some(false));
    assert_eq!(s.sound_bluetooth, Some(true));
    // The skipped replies leave nothing behind for the next command.
    assert_eq!(drv.status().unwrap().battery_percent, Some(100));
}

// protocol.md §11: a firmware that does not drop the packet after PrintEnd answers the
// one-way heartbeat of the cleanup. That late DD must not be read as another command's reply.
#[test]
fn the_late_heartbeat_reply_of_a_cleanup_is_skipped() {
    for next in ["settings", "status", "print"] {
        let (sim, transport) = Simulator::start(SimConfig {
            quirk_drop_after_end: false,
            ..SimConfig::b21_pro()
        });
        let mut drv = NiimbotDriver::new(Box::new(transport));
        drv.connect().unwrap();
        let control = JobControl::new();
        control.cancel();
        let err = drv.print(&small_job(), &control).unwrap_err();
        assert_eq!(err, DeviceError::Cancelled, "{next}");
        // The simulator has answered the heartbeat when it has taken it from the link.
        wait_for_commands(&sim, 0xDC, 1);

        match next {
            "settings" => {
                let s = drv.settings().unwrap();
                assert_eq!(s.auto_off_level, Some(2), "{next}");
                assert_eq!(s.sound_power, Some(true), "{next}");
            }
            "status" => {
                // Twice: the first answer must not leave a reply that shifts the second.
                for _ in 0..2 {
                    let st = drv.status().unwrap();
                    assert_eq!(st.battery_percent, Some(100), "{next}");
                    assert!(st.paper.is_some(), "{next}");
                }
            }
            _ => {}
        }
        let report = drv.print(&small_job(), &JobControl::new()).unwrap();
        assert_eq!(report.pages_printed, 1, "{next}");
        assert_eq!(sim.log().pages.len(), 1, "{next}");
    }
}

#[test]
fn hub_settings_on_fake_printer() {
    use labely_core::services::DeviceSettings;
    let dir = tempfile::tempdir().unwrap();
    let hub = Hub::new();
    let address = format!("fake:{}", dir.path().display());
    hub.connect(&address).unwrap();
    let s = hub
        .set_settings(
            &address,
            &DeviceSettings {
                auto_off_level: Some(3),
                ..DeviceSettings::default()
            },
        )
        .unwrap();
    assert_eq!(s.auto_off_level, Some(3));
    hub.calibrate(&address, MediaType::Gap).unwrap();
    assert!(dir.path().join("calibrate-0001.json").exists());
}

#[test]
fn font_add_loads_a_font_file_into_the_renderer() {
    let mut s = labely_core::Session::new(labely_printers::default_services());
    let dir = tempfile::tempdir().unwrap();
    let font = dir.path().join("bold.ttf");
    let src =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../render/fonts/NotoSans-Bold.ttf");
    std::fs::copy(src, &font).unwrap();
    let e = s.execute("font.add", serde_json::json!({ "path": font }));
    assert!(e.ok, "{:?}", e.error);
    let r = e.result.unwrap();
    assert_eq!(r["added"], serde_json::json!(["Noto Sans"]));
    assert!(
        r["fonts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "Noto Sans")
    );

    let junk = dir.path().join("junk.ttf");
    std::fs::write(&junk, b"hello").unwrap();
    let e = s.execute("font.add", serde_json::json!({ "path": junk }));
    let err = e.error.unwrap();
    assert_eq!(err.param.as_deref(), Some("path"));
    assert!(err.message.contains("not a TrueType"), "{}", err.message);

    let missing = dir.path().join("missing.otf");
    let e = s.execute("font.add", serde_json::json!({ "path": missing }));
    assert_eq!(e.error.unwrap().code, labely_core::ErrorCode::NotFound);
}

#[test]
fn native_ble_host_prints_through_simulator() {
    use labely_printers::sim::SimBleHost;
    let host = std::sync::Arc::new(SimBleHost::b21_pro());
    let hub = Hub::new().with_native_ble(host.clone());
    let found = hub.scan(100).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].address, "ble:SIM-B21");
    assert_eq!(
        found[0].model.as_ref().map(|m| m.id.as_str()),
        Some("niimbot.b21_pro")
    );

    let info = hub.connect("ble:SIM-B21").unwrap();
    assert!(info.connected);
    assert_eq!(info.serial.as_deref(), Some("SIM0000001"));
    assert!(hub.scan(100).unwrap()[0].connected);

    // Small page: the BLE packet gap (10 ms) applies per row.
    let mut page = Bitmap1::new(96, 24);
    for x in 0..96 {
        page.set(x, x % 24, true);
    }
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![page], PagePlanes::None)),
        copies: 2,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    };
    let report = hub.print("ble:SIM-B21", job, &JobControl::new()).unwrap();
    assert_eq!(report.pages_printed, 2); // copies count
    let log = host.log().unwrap();
    assert_eq!(log.pages.len(), 1);
    assert_eq!(log.pages[0].1, 2);
    hub.disconnect("ble:SIM-B21").unwrap();
    assert!(hub.connect("ble:OTHER").is_err());
}

/// Issue #73: a connection whose link dropped is removed from the hub, so the next scan
/// shows the printer as not connected and `connect` opens a new link.
#[test]
fn hub_evicts_a_connection_whose_link_dropped() {
    use labely_printers::sim::SimBleHost;
    let host = std::sync::Arc::new(SimBleHost::b21_pro());
    let hub = Hub::new().with_native_ble(host.clone());
    // The hub key carries the model option.
    let address = "ble:SIM-B21?model=niimbot.b21_pro";
    hub.connect(address).unwrap();
    hub.status(address).unwrap();

    host.drop_link();
    std::thread::sleep(std::time::Duration::from_millis(50));
    let err = hub.status(address).unwrap_err();
    assert!(matches!(err, DeviceError::Disconnected), "{err:?}");
    assert!(hub.connected().is_empty());
    assert!(!hub.scan(100).unwrap()[0].connected);
    // Not the cached connection: the new link answers.
    assert!(hub.connect(address).unwrap().connected);
    hub.status(address).unwrap();

    // A dropped link reported from outside (the shell) is evicted without a driver call.
    host.drop_link();
    let lost = host.last_conn_id();
    assert!(hub.evict(address, lost));
    assert!(hub.connected().is_empty());
    hub.connect(address).unwrap();
    hub.status(address).unwrap();

    // A late report about that link leaves the new connection alone (issue #256).
    assert!(!hub.evict(address, lost));
    assert!(host.link_open(), "the new link was closed");
    hub.status(address).unwrap();
    hub.disconnect(address).unwrap();
}

/// Issue #87: a failed protocol handshake closes the native link, so the printer is free
/// and a later connect opens a new one.
#[test]
fn failed_handshake_closes_the_native_link() {
    use labely_printers::sim::SimBleHost;
    let host = std::sync::Arc::new(SimBleHost::b21_pro());
    let hub = Hub::new().with_native_ble(host.clone());
    let address = "ble:SIM-B21";

    host.set_refuse_connect(true);
    let err = hub.connect(address).unwrap_err();
    assert!(matches!(err, DeviceError::Unavailable(_)), "{err:?}");
    assert_eq!(host.links_opened(), 1);
    assert!(!host.link_open(), "the link stayed open");
    assert!(hub.connected().is_empty());
    assert!(!hub.scan(100).unwrap()[0].connected);

    host.set_refuse_connect(false);
    assert!(hub.connect(address).unwrap().connected);
    assert_eq!(host.links_opened(), 2);
    assert!(host.link_open());
    hub.status(address).unwrap();
    hub.disconnect(address).unwrap();
    assert!(!host.link_open());
}

/// Every NIIMBOT model in the registry prints on a simulator set up for it: the task
/// resolves, the job completes and the pages arrive as prepared for the head.
#[test]
fn every_registered_model_prints_on_the_simulator() {
    let registry = Registry::builtin();
    let models: Vec<_> = registry
        .models()
        .iter()
        .filter(|m| m.driver == "niimbot")
        .collect();
    // 57 models of the vendor list and the nine OSS-only ones (ADR-0036).
    assert_eq!(models.len(), 66);
    for model in models {
        assert!(!model.model_codes.is_empty(), "{} has no code", model.id);
        let (sim, transport) = Simulator::start(SimConfig::for_model(model));
        // The model guessed from the BLE name decides between models that share a code.
        let by_name = registry.guess_by_name(&model.name).cloned();
        let mut drv = NiimbotDriver::new(Box::new(transport)).with_fallback_model(by_name);
        let id = drv.connect().unwrap();
        let resolved = registry.by_id(&id.model.unwrap().id).unwrap();
        assert_eq!(resolved.task, model.task, "{}", model.id);
        assert_eq!(resolved.head_dots, model.head_dots, "{}", model.id);

        // Taller than one check-line interval, so the B21 tasks send a check-line.
        let (w, h) = (model.head_dots.min(96), 230);
        let mut label = Bitmap1::new(w, h);
        for y in 0..h {
            label.set(y % w, y, true);
        }
        let job = PrintRequest {
            pages: Arc::new(MemoryPages::new(vec![label.clone()], PagePlanes::None)),
            copies: 2,
            density: model.density.default,
            media: MediaType::Gap,
            cut: None,
        };
        let control = JobControl::new();
        let report = drv
            .print(&job, &control)
            .unwrap_or_else(|e| panic!("{} ({}): {e}", model.id, model.task));
        assert_eq!(report.pages_printed, 2, "{}", model.id);
        assert_eq!(control.progress(), (2, 2), "{}", model.id);

        let log = sim.log();
        let expected = prepare_for_head(&label, resolved);
        let copies: u32 = log.pages.iter().map(|p| u32::from(p.1)).sum();
        assert_eq!(copies, 2, "{}", model.id);
        for (page, _) in &log.pages {
            assert_eq!(page, &expected, "{} ({})", model.id, model.task);
        }
        let per_copy = matches!(model.task.as_str(), "b21_v1" | "b21_l2b");
        assert_eq!(
            log.pages.len(),
            if per_copy { 2 } else { 1 },
            "{}",
            model.id
        );
        assert_eq!(
            log.commands.contains(&0x86),
            per_copy,
            "{}: check-lines",
            model.id
        );
    }
}

/// Two pages with two copies each: every task reports four printed labels, so the page
/// counting (PageIndex on the old D11, PrintEnd polls on the B21) holds past one page.
#[test]
fn every_registered_model_counts_the_copies_of_two_pages() {
    let registry = Registry::builtin();
    for model in registry.models().iter().filter(|m| m.driver == "niimbot") {
        let (sim, transport) = Simulator::start(SimConfig::for_model(model));
        let by_name = registry.guess_by_name(&model.name).cloned();
        let mut drv = NiimbotDriver::new(Box::new(transport)).with_fallback_model(by_name);
        let id = drv.connect().unwrap();
        let resolved = registry.by_id(&id.model.unwrap().id).unwrap();

        let w = model.head_dots.min(96);
        let mut first = Bitmap1::new(w, 24);
        let mut second = Bitmap1::new(w, 24);
        for y in 0..24 {
            first.set(y, y, true);
            second.set(w - 1 - y, y, true);
        }
        let job = PrintRequest {
            pages: Arc::new(MemoryPages::new(
                vec![first.clone(), second.clone()],
                PagePlanes::None,
            )),
            copies: 2,
            density: model.density.default,
            media: MediaType::Gap,
            cut: None,
        };
        let control = JobControl::new();
        let report = drv
            .print(&job, &control)
            .unwrap_or_else(|e| panic!("{} ({}): {e}", model.id, model.task));
        assert_eq!(report.pages_printed, 4, "{}", model.id);
        assert_eq!(control.progress(), (4, 4), "{}", model.id);

        let log = sim.log();
        let copies: u32 = log.pages.iter().map(|p| u32::from(p.1)).sum();
        assert_eq!(copies, 4, "{}", model.id);
        let mut seen: Vec<_> = log.pages.iter().map(|p| p.0.clone()).collect();
        seen.dedup();
        // The simulator may report a page wider than it was sent, padded on the right.
        let width = seen.first().map_or(0, Bitmap1::width);
        assert_eq!(
            seen,
            vec![
                prepare_for_head(&first, resolved).pad_to_width(width, 0),
                prepare_for_head(&second, resolved).pad_to_width(width, 0)
            ],
            "{} ({})",
            model.id,
            model.task
        );
    }
}

#[test]
fn ble_name_decides_between_models_that_share_a_code() {
    let registry = Registry::builtin();
    let d11 = registry.by_id("niimbot.d11").unwrap();
    let hi = registry.by_id("niimbot.hi_nb_d11").unwrap();
    assert_eq!(d11.model_codes, hi.model_codes);
    for (name, expected) in [("D11-A1B2C3", d11), ("Hi-NB-D11-0001", hi)] {
        let (_sim, transport) = Simulator::start(SimConfig::for_model(expected));
        let mut drv = NiimbotDriver::new(Box::new(transport))
            .with_fallback_model(registry.guess_by_name(name).cloned());
        assert_eq!(drv.connect().unwrap().model.unwrap().id, expected.id);
    }
    // Without a name the first model registered for the code is used.
    let (_sim, transport) = Simulator::start(SimConfig::for_model(hi));
    let mut drv = NiimbotDriver::new(Box::new(transport));
    assert_eq!(drv.connect().unwrap().model.unwrap().id, d11.id);
}

/// A 96 x 40 label with a black frame row and a red bar.
fn two_color_label() -> (Bitmap1, Bitmap1) {
    let (w, h) = (96, 40);
    let (mut black, mut red) = (Bitmap1::new(w, h), Bitmap1::new(w, h));
    for x in 0..w {
        black.set(x, 2, true);
    }
    for y in 10..20 {
        for x in 8..40 {
            red.set(x, y, true);
        }
        // Rows with both colours.
        black.set(60, y, true);
    }
    (black, red)
}

fn connect_sim(config: SimConfig) -> (Simulator, NiimbotDriver) {
    let (sim, transport) = Simulator::start(config);
    let mut drv = NiimbotDriver::new(Box::new(transport));
    assert!(drv.connect().is_ok(), "the simulator answers the handshake");
    (sim, drv)
}

#[test]
fn two_colour_job_reaches_a_colour_printer_as_two_planes() {
    let (sim, mut drv) = connect_sim(SimConfig {
        color: true,
        ..SimConfig::b21_pro()
    });
    let (black, red) = two_color_label();
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(
            vec![black.clone()],
            PagePlanes::Red(vec![red.clone()]),
        )),
        copies: 1,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    };
    let report = drv.print(&job, &JobControl::new()).unwrap();
    assert_eq!(report.pages_printed, 1);

    let log = sim.log();
    let model = Registry::builtin().by_id("niimbot.b21_pro").unwrap();
    assert_eq!(log.color_mode, Some(1));
    assert!(log.commands.contains(&0x8A));
    assert!(!log.commands.iter().any(|c| matches!(c, 0x84 | 0x85)));
    assert_eq!(log.pages[0].0, prepare_for_head(&black, model));
    assert_eq!(log.red_pages, vec![prepare_for_head(&red, model)]);
}

#[test]
fn red_prints_black_on_a_printer_without_a_second_colour() {
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    let (black, red) = two_color_label();
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(
            vec![black.clone()],
            PagePlanes::Red(vec![red.clone()]),
        )),
        copies: 1,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    };
    drv.print(&job, &JobControl::new()).unwrap();

    let log = sim.log();
    assert_eq!(log.color_mode, Some(0));
    assert!(!log.commands.contains(&0x8A));
    assert!(log.red_pages.is_empty());
    let page = &log.pages[0].0;
    assert_eq!(page.count_black(), black.count_black() + red.count_black());
    assert!(page.get(8, 10) && page.get(60, 10) && page.get(0, 2));

    // A plane count that does not match the pages is refused.
    let bad = PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![black], PagePlanes::Red(Vec::new()))),
        ..job
    };
    assert!(matches!(
        drv.print(&bad, &JobControl::new()),
        Err(DeviceError::Other(_))
    ));
}

#[test]
fn gray_job_reaches_the_printer_with_its_levels() {
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    let (w, h) = (96u32, 300u32);
    let mut gray = Gray4::new(w, h);
    for y in 20..h {
        for x in 0..w {
            // A ramp, flat areas (runs) and noise-like columns.
            let level = match x {
                0..=31 => (x / 2) as u8,
                32..=79 => 9,
                _ => ((x + y) % 16) as u8,
            };
            gray.set(x, y, level);
        }
    }
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(
            vec![Bitmap1::new(w, h)],
            PagePlanes::Gray(vec![gray.clone()]),
        )),
        copies: 2,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    };
    let report = drv.print(&job, &JobControl::new()).unwrap();
    assert_eq!(report.pages_printed, 2);

    let log = sim.log();
    let model = Registry::builtin().by_id("niimbot.b21_pro").unwrap();
    assert_eq!(log.color_mode, Some(3));
    assert!(log.commands.contains(&0x8D));
    assert_eq!(log.gray_pages, vec![prepare_gray_for_head(&gray, model)]);
    assert_eq!(log.pages[0].1, 2);
}

#[test]
fn gray_falls_back_to_the_bitmap_when_the_task_has_no_gray_rows() {
    let registry = Registry::builtin();
    let model = registry.by_id("niimbot.b1").unwrap();
    let (sim, mut drv) = connect_sim(SimConfig::for_model(model));
    let mut page = Bitmap1::new(96, 10);
    page.set(5, 5, true);
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(
            vec![page.clone()],
            PagePlanes::Gray(vec![Gray4::new(96, 10)]),
        )),
        copies: 1,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    };
    drv.print(&job, &JobControl::new()).unwrap();
    let log = sim.log();
    assert!(log.gray_pages.is_empty());
    assert_eq!(log.pages[0].0, prepare_for_head(&page, model));
}

#[test]
fn half_cut_is_set_before_the_job() {
    let registry = Registry::builtin();
    let model = registry.by_id("niimbot.h1s").unwrap();
    let (sim, mut drv) = connect_sim(SimConfig::for_model(model));
    let mut page = Bitmap1::new(96, 10);
    page.set(5, 5, true);
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![page], PagePlanes::None)),
        copies: 1,
        density: 2,
        media: MediaType::Gap,
        cut: Some(CutMode::Half),
    };
    drv.print(&job, &JobControl::new()).unwrap();
    let log = sim.log();
    assert_eq!(log.half_cut, Some(true));
    let at = |c: u8| log.commands.iter().position(|x| *x == c).unwrap();
    assert!(at(0x5C) < at(0x01));
    // The H1S page size carries the cut fields; they stay zero.
    assert_eq!((log.page_size_len, log.cut), (Some(9), Some((0, 0))));
}

/// An "L" in the top left corner and one dot further down: no turn or mirror maps it to itself.
fn asymmetric_label(width: u32, height: u32) -> Bitmap1 {
    let mut b = Bitmap1::new(width, height);
    for (x, y) in [(0, 0), (1, 0), (2, 0), (0, 1), (0, 2), (0, 3), (5, 7)] {
        b.set(x, y, true);
    }
    b
}

/// Issue #89: a document's width is the side across the head for a `left` model too, so the
/// driver sends the page as rendered: label row `y` is printer row `y`.
#[test]
fn left_model_page_reaches_the_printer_unturned() {
    let registry = Registry::builtin();
    for id in ["niimbot.d11", "niimbot.d110", "niimbot.h1s"] {
        let model = registry.by_id(id).unwrap();
        assert_eq!(model.print_direction, PrintDirection::Left, "{id}");
        assert_eq!(model.head_dots, 96, "{id}");
        let (sim, mut drv) = connect_sim(SimConfig::for_model(model));
        // 12 × 40 mm at 203 dpi.
        let label = asymmetric_label(96, 320);
        let job = PrintRequest {
            pages: Arc::new(MemoryPages::new(vec![label.clone()], PagePlanes::None)),
            copies: 1,
            density: 2,
            media: MediaType::Gap,
            cut: None,
        };
        drv.print(&job, &JobControl::new()).unwrap();
        let log = sim.log();
        assert_eq!(log.pages.len(), 1, "{id}");
        let page = &log.pages[0].0;
        assert_eq!((page.width(), page.height()), (96, 320), "{id}");
        assert_eq!(page, &label, "{id}");
        assert!(page.get(2, 0) && page.get(0, 3) && page.get(5, 7), "{id}");
        assert!(!page.get(3, 0) && !page.get(0, 4), "{id}");
    }
}

/// The same for a `top` model: nothing changed there.
#[test]
fn top_model_page_reaches_the_printer_unturned() {
    let model = Registry::builtin().by_id("niimbot.b21_pro").unwrap();
    assert_eq!(model.print_direction, PrintDirection::Top);
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    let label = asymmetric_label(96, 320);
    let job = PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![label.clone()], PagePlanes::None)),
        copies: 1,
        density: 3,
        media: MediaType::Gap,
        cut: None,
    };
    drv.print(&job, &JobControl::new()).unwrap();
    assert_eq!(sim.log().pages[0].0, label);
}

#[test]
fn oss_only_models_are_registered() {
    let registry = Registry::builtin();
    for (id, code, name) in [
        ("niimbot.a1_pro", 7424, "A1_PRO-1234"),
        ("niimbot.a8", 256, "A8-1234"),
        ("niimbot.d11_h", 528, "D11_H-1234"),
        ("niimbot.d11_pro", 531, "D11_PRO-1234"),
        ("niimbot.d110_m", 2320, "D110_M-1234"),
        ("niimbot.d11s", 514, "D11S-1234"),
        ("niimbot.et10", 5376, "ET10-1234"),
        ("niimbot.h1", 3840, "H1-1234"),
        ("niimbot.hi_d110", 2305, "Hi-D110-1234"),
    ] {
        let model = registry.by_id(id).unwrap();
        assert!(model.model_codes.contains(&code), "{id}");
        assert_eq!(registry.guess_by_name(name).unwrap().id, id);
    }
    // A shared code still resolves to the vendor's model when the name does not say.
    assert_eq!(registry.by_code("niimbot", 256).unwrap().id, "niimbot.b3s");
    assert_eq!(
        registry.by_code("niimbot", 2305).unwrap().id,
        "niimbot.d110"
    );
    assert_eq!(
        registry.guess_by_name("H1S-1234").unwrap().id,
        "niimbot.h1s"
    );
}

// ---- Stream printers: ESC/POS, Phomemo, Marklife, TSPL, ZPL (docs/protocol-languages.md) ----

use labely_printers::stream::{Language, StreamDriver};
use labely_printers::stream_sim::{StreamSim, StreamSimState};

fn stream_job(label: &Bitmap1, copies: u16, density: u8) -> PrintRequest {
    PrintRequest {
        pages: Arc::new(MemoryPages::new(vec![label.clone()], PagePlanes::None)),
        copies,
        density,
        media: MediaType::Gap,
        cut: None,
    }
}

/// A stream driver on a simulator of model `id`; `None` if `id` is not a stream model.
fn try_connect_stream(id: &str) -> Option<(StreamSim, StreamDriver)> {
    let model = Registry::builtin().by_id(id)?;
    let (sim, transport) = StreamSim::start(model)?;
    let language = Language::of(model)?;
    let mut drv = StreamDriver::new(Box::new(transport), model.clone(), language);
    let identity = drv.connect().ok()?;
    (identity.model?.id == id).then_some((sim, drv))
}

fn connect_stream(id: &str) -> (StreamSim, StreamDriver) {
    match try_connect_stream(id) {
        Some(pair) => pair,
        None => unreachable!("{id} is a stream model with a simulator"),
    }
}

/// Every model of the other vendors prints on a simulator of its language, and the
/// pages arrive as prepared for the head.
#[test]
fn every_stream_model_prints_on_the_simulator() {
    let registry = Registry::builtin();
    let models: Vec<_> = registry
        .models()
        .iter()
        .filter(|m| m.driver != "niimbot")
        .collect();
    assert!(models.len() >= 15);
    for model in models {
        let (sim, mut drv) = connect_stream(&model.id);
        // Taller than one raster block, and wider than the narrowest head.
        let (w, h) = (120, 600);
        let mut label = Bitmap1::new(w, h);
        for y in 0..h {
            label.set(y % w, y, true);
            label.set(0, y, true);
        }
        let control = JobControl::new();
        let report = drv
            .print(&stream_job(&label, 2, model.density.default), &control)
            .unwrap_or_else(|e| panic!("{}: {e}", model.id));
        assert_eq!(report.pages_printed, 2, "{}", model.id);
        assert_eq!(control.progress(), (2, 2), "{}", model.id);

        let pages = sim.pages().unwrap_or_else(|e| panic!("{}: {e}", model.id));
        let expected = prepare_for_head(&label, model);
        assert!(expected.width() <= model.head_dots, "{}", model.id);
        assert_eq!(pages.iter().map(|p| p.1).sum::<u32>(), 2, "{}", model.id);
        for (page, _) in &pages {
            assert_eq!(page, &expected, "{}", model.id);
        }
        // TSPL and ZPL carry the copy count; the others get the page once per copy.
        let counted = matches!(model.driver.as_str(), "tspl" | "zpl");
        assert_eq!(pages.len(), if counted { 1 } else { 2 }, "{}", model.id);
    }
}

/// Labels fitted to their content (ADR-0050) come as pages of different lengths in one job
/// on continuous media: every stream language sends each page with its own row count.
#[test]
fn continuous_pages_reach_the_printer_at_their_own_length() {
    let registry = Registry::builtin();
    let models: Vec<_> = registry
        .models()
        .iter()
        .filter(|m| m.driver != "niimbot" && m.media.contains(&MediaType::Continuous))
        .collect();
    assert!(!models.is_empty());
    for model in models {
        let (sim, mut drv) = connect_stream(&model.id);
        let page = |h: u32| {
            let mut b = Bitmap1::new(96, h);
            for y in 0..h {
                b.set(y % 96, y, true);
            }
            b
        };
        let lengths = [96u32, 320, 40];
        let job = PrintRequest {
            pages: Arc::new(MemoryPages::new(
                lengths.iter().map(|h| page(*h)).collect(),
                PagePlanes::None,
            )),
            copies: 1,
            density: model.density.default,
            media: MediaType::Continuous,
            cut: None,
        };
        drv.print(&job, &JobControl::new())
            .unwrap_or_else(|e| panic!("{}: {e}", model.id));
        let pages = sim.pages().unwrap_or_else(|e| panic!("{}: {e}", model.id));
        let got: Vec<u32> = pages.iter().map(|p| p.0.height()).collect();
        assert_eq!(got, lengths, "{}", model.id);
        for ((sent, _), h) in pages.iter().zip(lengths) {
            assert_eq!(sent, &prepare_for_head(&page(h), model), "{}", model.id);
        }
    }
}

/// Issue #89 for the stream languages: the `left` label printers get the page unturned.
#[test]
fn left_stream_model_page_reaches_the_printer_unturned() {
    for id in ["phomemo.d30", "marklife.p12", "marklife.p15"] {
        let model = Registry::builtin().by_id(id).unwrap();
        assert_eq!(model.print_direction, PrintDirection::Left, "{id}");
        assert_eq!(model.head_dots, 96, "{id}");
        let (sim, mut drv) = connect_stream(id);
        let label = asymmetric_label(96, 320);
        drv.print(
            &stream_job(&label, 1, model.density.default),
            &JobControl::new(),
        )
        .unwrap_or_else(|e| panic!("{id}: {e}"));
        let pages = sim.pages().unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(pages.len(), 1, "{id}");
        assert_eq!(pages[0].0, label, "{id}");
    }
}

#[test]
fn stream_status_and_refusal_to_print() {
    for id in [
        "generic.escpos_58",
        "phomemo.m110",
        "generic.tspl_203",
        "generic.zpl_203",
    ] {
        let (sim, mut drv) = connect_stream(id);
        let st = drv.status().unwrap();
        assert_eq!(
            (st.lid_closed, st.paper_present),
            (Some(true), Some(true)),
            "{id}"
        );
        assert_eq!(st.battery_percent, None);

        sim.set_state(StreamSimState {
            paper_out: true,
            lid_open: false,
            silent: false,
        });
        let st = drv.status().unwrap();
        assert_eq!(
            (st.lid_closed, st.paper_present),
            (Some(true), Some(false)),
            "{id}"
        );
        let err = drv
            .print(&stream_job(&Bitmap1::new(64, 8), 1, 8), &JobControl::new())
            .unwrap_err();
        assert!(
            matches!(&err, DeviceError::Printer { message, .. } if message.contains("paper")),
            "{id}: {err}"
        );

        sim.set_state(StreamSimState {
            paper_out: false,
            lid_open: true,
            silent: false,
        });
        let err = drv
            .print(&stream_job(&Bitmap1::new(64, 8), 1, 8), &JobControl::new())
            .unwrap_err();
        assert!(
            matches!(&err, DeviceError::Printer { message, .. } if message.contains("cover")),
            "{id}: {err}"
        );
        assert!(sim.bytes().is_empty(), "{id}: nothing was sent to print");
    }
}

/// A printer that never answers still prints; its status is unknown.
#[test]
fn silent_stream_printer_prints() {
    for id in ["generic.escpos_80", "phomemo.d30", "marklife.p12"] {
        let (sim, mut drv) = connect_stream(id);
        sim.set_state(StreamSimState {
            paper_out: true,
            lid_open: true,
            silent: true,
        });
        let st = drv.status().unwrap();
        assert_eq!((st.lid_closed, st.paper_present), (None, None), "{id}");
        if id == "marklife.p12" {
            // The end-of-job wait is long; one silent Marklife job is covered by the
            // status check above.
            continue;
        }
        let report = drv
            .print(&stream_job(&Bitmap1::new(64, 8), 1, 1), &JobControl::new())
            .unwrap();
        assert_eq!(report.pages_printed, 1, "{id}");
        assert_eq!(sim.pages().unwrap().len(), 1, "{id}");
    }
}

#[test]
fn stream_job_bytes_follow_the_request() {
    // ESC/POS 80 mm cuts after each page.
    let (sim, mut drv) = connect_stream("generic.escpos_80");
    drv.print(&stream_job(&Bitmap1::new(64, 8), 2, 1), &JobControl::new())
        .unwrap();
    assert_eq!(
        labely_protocol::escpos::decode(&sim.bytes()).unwrap().cuts,
        2
    );

    // The request's cut wins over the model's: none leaves the paper uncut.
    let (sim, mut drv) = connect_stream("generic.escpos_80");
    let mut job = stream_job(&Bitmap1::new(64, 8), 2, 1);
    job.cut = Some(CutMode::None);
    drv.print(&job, &JobControl::new()).unwrap();
    assert_eq!(
        labely_protocol::escpos::decode(&sim.bytes()).unwrap().cuts,
        0
    );
    // A full cut is GS V 0, a partial cut GS V 1.
    for (cut, m) in [(CutMode::Full, 0u8), (CutMode::Partial, 1)] {
        let (sim, mut drv) = connect_stream("generic.escpos_80");
        let mut job = stream_job(&Bitmap1::new(64, 8), 1, 1);
        job.cut = Some(cut);
        drv.print(&job, &JobControl::new()).unwrap();
        let bytes = sim.bytes();
        assert!(bytes.windows(3).any(|w| w == [0x1D, b'V', m]), "{cut:?}");
    }

    // TSPL: size in mm at the model's dpi, the density clamped, the media of the job.
    let (sim, mut drv) = connect_stream("generic.tspl_203");
    let mut job = stream_job(&Bitmap1::new(320, 240), 3, 99);
    job.media = MediaType::Continuous;
    drv.print(&job, &JobControl::new()).unwrap();
    let labels = labely_protocol::tspl::decode(&sim.bytes()).unwrap();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].size_mm, (40.04, 30.03));
    assert_eq!(labels[0].density, Some(15));
    assert_eq!(
        labels[0].media,
        Some(labely_protocol::tspl::Media::Continuous)
    );
    assert_eq!(labels[0].copies, 3);

    // ZPL: darkness, mark sensing.
    let (sim, mut drv) = connect_stream("generic.zpl_300");
    let mut job = stream_job(&Bitmap1::new(320, 240), 1, 22);
    job.media = MediaType::BlackMark;
    drv.print(&job, &JobControl::new()).unwrap();
    let labels = labely_protocol::zpl::decode(&sim.bytes()).unwrap();
    assert_eq!(labels[0].darkness, Some(22));
    assert_eq!(
        labels[0].media,
        Some(labely_protocol::zpl::Media::BlackMark)
    );
    assert_eq!(labels[0].size, (320, 240));

    // The D30 prints along the tape. The document's width is already the side across the
    // head, so the page is sent as it is (issue #89).
    let (sim, mut drv) = connect_stream("phomemo.d30");
    drv.print(
        &stream_job(&Bitmap1::new(96, 320), 1, 1),
        &JobControl::new(),
    )
    .unwrap();
    let pages = sim.pages().unwrap();
    assert_eq!((pages[0].0.width(), pages[0].0.height()), (96, 320));
}

#[test]
fn stream_printer_prints_red_dots_black_and_stops_when_cancelled() {
    let (sim, mut drv) = connect_stream("phomemo.m02");
    let mut black = Bitmap1::new(64, 8);
    black.set(1, 1, true);
    let mut red = Bitmap1::new(64, 8);
    red.set(5, 5, true);
    let mut job = stream_job(&black, 1, 1);
    job.pages = Arc::new(MemoryPages::new(
        vec![black.clone(), black.clone()],
        PagePlanes::Red(vec![red.clone(), Bitmap1::new(64, 8)]),
    ));
    drv.print(&job, &JobControl::new()).unwrap();
    let pages = sim.pages().unwrap();
    assert_eq!(pages.len(), 2);
    assert!(pages[0].0.get(1, 1) && pages[0].0.get(5, 5));
    assert!(pages[1].0.get(1, 1) && !pages[1].0.get(5, 5));

    let (sim, mut drv) = connect_stream("phomemo.m02");
    let control = JobControl::new();
    control.cancel();
    assert_eq!(
        drv.print(&job, &control).unwrap_err(),
        DeviceError::Cancelled
    );
    assert!(sim.bytes().is_empty());
}

#[test]
fn hub_opens_stream_printers_by_address() {
    let hub = Hub::new();
    // sim: picks the simulator of the model's language.
    for id in ["phomemo.m110", "marklife.p15", "generic.zpl_203"] {
        let address = format!("sim:{id}");
        let info = hub.connect(&address).unwrap();
        assert_eq!(info.model.unwrap().id, id);
        let report = hub
            .print(
                &address,
                stream_job(&Bitmap1::new(64, 16), 2, 2),
                &JobControl::new(),
            )
            .unwrap();
        assert_eq!(report.pages_printed, 2, "{id}");
        hub.disconnect(&address).unwrap();
    }

    // tcp: with ?model= sends the model's language to the socket.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        use std::io::Read;
        let (mut s, _) = listener.accept().unwrap();
        let mut all = Vec::new();
        s.read_to_end(&mut all).unwrap();
        all
    });
    let address = format!("tcp:127.0.0.1:{port}?model=generic.tspl_203");
    let info = hub.connect(&address).unwrap();
    assert_eq!(info.model.unwrap().id, "generic.tspl_203");
    hub.print(
        &address,
        stream_job(&Bitmap1::new(64, 16), 1, 8),
        &JobControl::new(),
    )
    .unwrap();
    hub.disconnect(&address).unwrap();
    let received = server.join().unwrap();
    let job = received
        .strip_prefix(&labely_protocol::tspl::STATUS_REQUEST)
        .expect("the status request comes first");
    assert_eq!(labely_protocol::tspl::decode(job).unwrap().len(), 1);

    let err = hub.connect("tcp:127.0.0.1:1?model=nope.none").unwrap_err();
    assert!(matches!(err, DeviceError::NotFound(_)), "{err}");
    let err = hub.connect("tcp:127.0.0.1:1?speed=3").unwrap_err();
    assert!(matches!(err, DeviceError::NotFound(_)), "{err}");
}

/// A network printer that is switched off and on again: the dead connection is dropped, and
/// the next job goes out on a new one.
#[test]
fn a_tcp_printer_is_reached_again_after_a_power_cycle() {
    use std::io::Read;

    let hub = Hub::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (power_off, off) = std::sync::mpsc::channel::<()>();
    let (is_off, wait_off) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        // Leave most of the job unread, so closing resets the connection.
        s.read_exact(&mut [0]).unwrap();
        off.recv().unwrap();
        drop(s);
        is_off.send(()).unwrap();
        let (mut s, _) = listener.accept().unwrap();
        let mut all = Vec::new();
        s.read_to_end(&mut all).unwrap();
        all
    });
    let address = format!("tcp:127.0.0.1:{port}?model=generic.tspl_203");
    let print = || {
        hub.print(
            &address,
            stream_job(&Bitmap1::new(64, 16), 1, 8),
            &JobControl::new(),
        )
    };
    hub.connect(&address).unwrap();
    print().unwrap();
    power_off.send(()).unwrap();
    wait_off.recv().unwrap();
    assert_eq!(print().unwrap_err(), DeviceError::Disconnected);

    hub.connect(&address).unwrap();
    print().unwrap();
    hub.disconnect(&address).unwrap();
    let received = server.join().unwrap();
    let job = received
        .strip_prefix(&labely_protocol::tspl::STATUS_REQUEST)
        .expect("a new connection starts with the status request");
    assert_eq!(labely_protocol::tspl::decode(job).unwrap().len(), 1);
}

/// Pages that record which were asked for; page `fail` is an error and asking for page
/// `cancel` cancels the job.
#[derive(Debug)]
struct Watched {
    pages: MemoryPages,
    asked: std::sync::Mutex<Vec<usize>>,
    fail: Option<usize>,
    cancel: Option<(usize, Arc<JobControl>)>,
}

impl Watched {
    fn job(
        count: usize,
        fail: Option<usize>,
        cancel: Option<(usize, Arc<JobControl>)>,
    ) -> (Arc<Self>, PrintRequest) {
        let mut page = Bitmap1::new(64, 8);
        page.set(3, 3, true);
        let pages = Arc::new(Self {
            pages: MemoryPages::new(vec![page; count], PagePlanes::None),
            asked: std::sync::Mutex::new(Vec::new()),
            fail,
            cancel,
        });
        let job = PrintRequest {
            pages: pages.clone(),
            copies: 1,
            density: 3,
            media: MediaType::Gap,
            cut: None,
        };
        (pages, job)
    }

    fn asked(&self) -> Vec<usize> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl labely_core::services::PageSource for Watched {
    fn count(&self) -> usize {
        self.pages.count()
    }
    fn planes(&self) -> labely_core::services::PlaneKind {
        self.pages.planes()
    }
    fn page(&self, index: usize) -> Result<Arc<labely_core::services::PrintPage>, DeviceError> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(index);
        if self.fail == Some(index) {
            return Err(DeviceError::Other(format!("cannot render page {index}")));
        }
        if let Some((at, control)) = &self.cancel
            && *at == index
        {
            control.cancel();
        }
        self.pages.page(index)
    }
}

/// Issue #100: the drivers ask for a page when they are about to send it, so a job that is
/// cancelled or fails half-way asks for no later page, and the printer is left idle.
#[test]
fn niimbot_asks_for_pages_one_at_a_time() {
    use labely_core::services::PageSource;
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    let (pages, job) = Watched::job(3, None, None);
    assert_eq!(
        drv.print(&job, &JobControl::new()).unwrap().pages_printed,
        3
    );
    assert_eq!((pages.asked(), sim.log().pages.len()), (vec![0, 1, 2], 3));

    // A page that fails: the pages before it were sent, the ones after it never asked for.
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    let (pages, job) = Watched::job(4, Some(2), None);
    let err = drv.print(&job, &JobControl::new()).unwrap_err();
    assert_eq!(err, DeviceError::Other("cannot render page 2".into()));
    assert_eq!((pages.asked(), sim.log().pages.len()), (vec![0, 1, 2], 2));
    assert!(
        sim.log().commands.contains(&0xF3),
        "PrintEnd leaves it idle"
    );
    let (_, job) = Watched::job(1, None, None);
    assert_eq!(
        drv.print(&job, &JobControl::new()).unwrap().pages_printed,
        1
    );

    // A cancel while page 1 is on its way: page 1 is not sent and page 2 not asked for.
    let (sim, mut drv) = connect_sim(SimConfig::b21_pro());
    let control = Arc::new(JobControl::new());
    let (pages, job) = Watched::job(4, None, Some((1, control.clone())));
    assert_eq!(
        drv.print(&job, &control).unwrap_err(),
        DeviceError::Cancelled
    );
    assert_eq!((pages.asked(), sim.log().pages.len()), (vec![0, 1], 1));
    assert_eq!(pages.count(), 4);
}

#[test]
fn stream_printer_asks_for_pages_one_at_a_time() {
    let (sim, mut drv) = connect_stream("phomemo.m02");
    let (pages, job) = Watched::job(4, Some(2), None);
    let err = drv.print(&job, &JobControl::new()).unwrap_err();
    assert_eq!(err, DeviceError::Other("cannot render page 2".into()));
    assert_eq!(
        (pages.asked(), sim.pages().unwrap().len()),
        (vec![0, 1, 2], 2)
    );

    let (sim, mut drv) = connect_stream("phomemo.m02");
    let control = Arc::new(JobControl::new());
    let (pages, job) = Watched::job(4, None, Some((1, control.clone())));
    assert_eq!(
        drv.print(&job, &control).unwrap_err(),
        DeviceError::Cancelled
    );
    assert_eq!((pages.asked(), sim.pages().unwrap().len()), (vec![0, 1], 1));
}

#[test]
fn hub_prints_through_every_non_v4_simulator() {
    // sim:<model> runs that model's simulator config, not the B21 Pro's (issue #88):
    // a model with a non-v4 task needs firmware 2.00 and its own quirks, and timed out
    // when the B21 Pro config was used.
    let hub = Hub::new();
    let models: Vec<_> = Registry::builtin()
        .models()
        .iter()
        .filter(|m| !matches!(m.task.as_str(), "auto" | "d110m_v4"))
        .collect();
    assert!(
        models.len() > 5,
        "the registry should list the non-v4 models"
    );
    for model in models {
        let address = format!("sim:{}", model.id);
        // The simulator identifies itself by model code, and two models can share one,
        // so this asserts the print, not the reported id.
        hub.connect(&address)
            .unwrap_or_else(|e| panic!("{}: connect: {e}", model.id));
        let job = PrintRequest {
            pages: Arc::new(MemoryPages::new(
                vec![Bitmap1::new(64, 16)],
                PagePlanes::None,
            )),
            copies: 1,
            density: 3,
            media: MediaType::Gap,
            cut: None,
        };
        let report = hub
            .print(&address, job, &JobControl::new())
            .unwrap_or_else(|e| panic!("{}: print: {e}", model.id));
        assert_eq!(report.pages_printed, 1, "{}", model.id);
        hub.disconnect(&address).unwrap();
    }
}
