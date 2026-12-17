//! NIIMBOT driver: executes `labely_protocol::niimbot` programs over a [`Transport`].

use std::time::{Duration, Instant};

use labely_core::document::MediaType;
use labely_core::services::{
    CutMode, DeviceError, DeviceSettings, DeviceStatus, JobControl, PagePlane, PaperInfo,
    PlaneKind, PrintPage, PrintReport, PrintRequest,
};
use labely_core::{Bitmap1, Gray4};
use labely_protocol::niimbot::job::{self, JobPlan, JobSettings, Page, PrintTask, Retry, Step};
use labely_protocol::niimbot::request::{
    self, ColorMode, HeartbeatType, InfoType, LabelType, SoundKind,
};
use labely_protocol::niimbot::response::{self, ConnectResult, ParseError, ProtocolVersion};
use labely_protocol::niimbot::{Decoder, Packet, cmd};
use labely_protocol::{GrayView, RasterError, RasterView};
use labely_transport::{Transport, TransportError};
use tracing::{debug, trace};

use crate::driver::{
    Driver, Identity, drain_input, prepare_for_head, prepare_gray_for_head, union,
};
use crate::registry::{Model, Registry};

/// Reply timeout for one request.
const REPLY_TIMEOUT: Duration = Duration::from_millis(2000);
const CONNECT_ATTEMPTS: u32 = 5;
/// Calibration feeds labels until the sensor finds an edge; allow it time.
const CALIBRATE_TIMEOUT: Duration = Duration::from_secs(20);
/// Settings reads are optional; give up quickly on firmware that ignores them.
const SETTING_TIMEOUT: Duration = Duration::from_millis(800);
/// How long the printer may take to count one more page, however much its percentages move.
/// It runs per page, so a job may have any number of them. The longest page there can be
/// (65 535 rows, 8.2 m at 203 dpi) fits in it at 10 mm/s.
const PAGE_DEADLINE: Duration = Duration::from_secs(15 * 60);
/// Model ids whose lid bit is inverted (docs/protocol.md §9).
const LID_INVERTED: &[u16] = &[
    512, 513, 514, 2304, 1792, 3584, 5120, 2560, 3840, 4352, 272, 273, 274,
];

/// NIIMBOT printer over any transport.
pub struct NiimbotDriver {
    transport: Box<dyn Transport>,
    decoder: Decoder,
    model: Option<Model>,
    model_code: Option<u16>,
    protocol: ProtocolVersion,
    /// The printer reported a second colour at connect (0xB5 byte 10).
    color: bool,
    /// Model to assume if the printer's model code is unknown.
    fallback_model: Option<Model>,
    /// Last page reported by an unsolicited PageIndex (old D11 task).
    page_index: u16,
    /// A print job is running: a PrintStatus reply that no request waits for is checked
    /// for its error byte (protocol.md §5.4).
    in_job: bool,
}

/// A page of a job as it goes to the head.
enum Prepared {
    Mono(Bitmap1),
    /// The black and the red plane.
    TwoColor(Bitmap1, Bitmap1),
    Gray(Gray4),
}

/// Where a job stands between its steps.
struct Run {
    printed: u32,
    /// The job has a wait step, which counts the pages. Without one every copy is sent
    /// as a page: the answered PageEnds are counted.
    counted: bool,
    /// Between pages: before the job starts, and after PrintStart or a PageEnd has been
    /// answered. A cancelled job stops here, never inside a page.
    at_boundary: bool,
}

impl Run {
    fn new(counted: bool) -> Self {
        Self {
            printed: 0,
            counted,
            at_boundary: true,
        }
    }
}

/// The progress of a `WaitPages` step (protocol.md §5.4).
struct PageWait {
    stall: Duration,
    /// Last page counter and print and feed percentages, and when one of them changed.
    last: (u16, u8, u8),
    changed: Instant,
    /// Highest page counter, and when it was reached.
    highest: u16,
    advanced: Instant,
}

impl PageWait {
    fn new(stall: Duration, now: Instant) -> Self {
        Self {
            stall,
            last: (0, 0, 0),
            changed: now,
            highest: 0,
            advanced: now,
        }
    }

    fn update(&mut self, state: (u16, u8, u8), now: Instant) {
        if state != self.last {
            self.last = state;
            self.changed = now;
        }
        if state.0 > self.highest {
            self.highest = state.0;
            self.advanced = now;
        }
    }

    /// Nothing moves any more, or values go up and down and no page gets done.
    fn stalled(&self, now: Instant) -> bool {
        now.duration_since(self.changed) > self.stall
            || now.duration_since(self.advanced) > PAGE_DEADLINE
    }
}

/// Whether `steps` wait for the printer to count the pages.
fn has_wait(steps: &[Step]) -> bool {
    steps
        .iter()
        .any(|s| matches!(s, Step::WaitPages { .. } | Step::WaitPageIndex { .. }))
}

impl std::fmt::Debug for NiimbotDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NiimbotDriver")
            .field("transport", self.transport.info())
            .field("model", &self.model.as_ref().map(|m| &m.id))
            .field("protocol", &self.protocol)
            .finish()
    }
}

fn io_err(e: TransportError) -> DeviceError {
    match e {
        TransportError::Disconnected => DeviceError::Disconnected,
        other => DeviceError::Other(other.to_string()),
    }
}

/// The error of a PrintStatus reply (protocol.md §5.4, error byte).
fn status_error(e: response::PrinterError) -> DeviceError {
    DeviceError::Printer {
        message: format!("{e:?}"),
        hint: e.hint().into(),
    }
}

fn parse_err(e: ParseError) -> DeviceError {
    match e {
        ParseError::Printer(p) => DeviceError::Printer {
            message: format!("{p:?}"),
            hint: p.hint().to_owned(),
        },
        other => DeviceError::Other(other.to_string()),
    }
}

fn label_type(media: MediaType) -> LabelType {
    match media {
        MediaType::Gap => LabelType::Gap,
        MediaType::BlackMark => LabelType::BlackMark,
        MediaType::Continuous => LabelType::Continuous,
        MediaType::Transparent => LabelType::Transparent,
    }
}

fn media_from_code(code: u8) -> Option<MediaType> {
    match LabelType::from_code(code)? {
        LabelType::Gap | LabelType::BlackMarkGap => Some(MediaType::Gap),
        LabelType::BlackMark => Some(MediaType::BlackMark),
        LabelType::Continuous => Some(MediaType::Continuous),
        LabelType::Transparent => Some(MediaType::Transparent),
        _ => None,
    }
}

impl NiimbotDriver {
    pub fn new(transport: Box<dyn Transport>) -> Self {
        Self {
            transport,
            decoder: Decoder::new(),
            model: None,
            model_code: None,
            protocol: ProtocolVersion(0),
            color: false,
            fallback_model: None,
            page_index: 0,
            in_job: false,
        }
    }

    /// Model to use when the printer reports an unknown code (e.g. from the BLE name).
    pub fn with_fallback_model(mut self, model: Option<Model>) -> Self {
        self.fallback_model = model;
        self
    }

    fn send(&mut self, packet: &Packet) -> Result<(), DeviceError> {
        let bytes = packet.encode_request();
        trace!(tx = ?bytes, "niimbot tx");
        self.transport.send(&bytes).map_err(io_err)
    }

    /// Wait for a reply with one of the commands in `accept` (or a generic error /
    /// not-supported reply). Any other packet is skipped: it is unsolicited, or the late
    /// reply of an earlier request (protocol.md §1). During a print job a skipped
    /// PrintStatus reply with an error ends the wait with that error (protocol.md §5.4).
    fn wait_for(&mut self, accept: &[u8], timeout: Duration) -> Result<Packet, DeviceError> {
        self.wait_where(accept, timeout, |_| true)
    }

    /// As [`Self::wait_for`], but a reply with an accepted command is also skipped unless
    /// `answers` says it is the answer to this request.
    fn wait_where(
        &mut self,
        accept: &[u8],
        timeout: Duration,
        answers: impl Fn(&Packet) -> bool,
    ) -> Result<Packet, DeviceError> {
        let deadline = Instant::now() + timeout;
        loop {
            while let Some(res) = self.decoder.next_packet() {
                match res {
                    Ok(p) if p.cmd == cmd::ERROR || p.cmd == cmd::NOT_SUPPORTED => {
                        trace!(rx = p.cmd, "niimbot rx");
                        return Ok(p);
                    }
                    // The old D11 task counts pages this way; a report can come at any time.
                    Ok(p) if p.cmd == cmd::PAGE_INDEX => {
                        if p.payload.len() >= 2 {
                            self.page_index = u16::from_be_bytes([p.payload[0], p.payload[1]]);
                            if accept.contains(&cmd::PAGE_INDEX) {
                                return Ok(p);
                            }
                        } else {
                            debug!(cmd = p.cmd, "ignoring unsolicited packet");
                        }
                    }
                    Ok(p) if accept.contains(&p.cmd) && answers(&p) => {
                        trace!(rx = p.cmd, "niimbot rx");
                        return Ok(p);
                    }
                    // The reply to the one-way PrintStatus of a D110M_V4 page (protocol.md
                    // §5.4): no request waits for it, its error still stops the job.
                    Ok(p) if self.in_job && p.cmd == cmd::PRINT_STATUS_RESP => {
                        match response::print_status(&p) {
                            Ok(response::PrintStatus { error: Some(e), .. }) => {
                                trace!(rx = p.cmd, "niimbot rx");
                                return Err(status_error(e));
                            }
                            _ => debug!(cmd = p.cmd, "ignoring unsolicited packet"),
                        }
                    }
                    Ok(p) => debug!(cmd = p.cmd, "ignoring unsolicited packet"),
                    Err(e) => debug!(%e, "dropping corrupt frame"),
                }
            }
            let now = Instant::now();
            if now >= deadline {
                let expect = accept.first().copied().unwrap_or(0);
                return Err(DeviceError::Timeout(format!("no reply 0x{expect:02X}")));
            }
            if let Some(bytes) = self.transport.recv(deadline - now).map_err(io_err)? {
                self.decoder.push(&bytes);
            }
        }
    }

    fn exchange(&mut self, packet: &Packet, expect: u8) -> Result<Packet, DeviceError> {
        self.send(packet)?;
        self.wait_for(&[expect], REPLY_TIMEOUT)
    }

    fn drain_input(&mut self) {
        drain_input(&mut *self.transport, Duration::from_millis(1));
        self.decoder.clear();
    }

    /// Send `packet` and parse the reply with `parse`; `None` if the printer does not answer
    /// or does not support the request.
    fn try_read<T>(
        &mut self,
        packet: &Packet,
        expect: u8,
        parse: impl Fn(&Packet) -> Result<T, ParseError>,
    ) -> Result<Option<T>, DeviceError> {
        self.try_read_where(packet, expect, |_| true, parse)
    }

    /// As [`Self::try_read`], with the replies `answers` rejects skipped.
    fn try_read_where<T>(
        &mut self,
        packet: &Packet,
        expect: u8,
        answers: impl Fn(&Packet) -> bool,
        parse: impl Fn(&Packet) -> Result<T, ParseError>,
    ) -> Result<Option<T>, DeviceError> {
        self.send(packet)?;
        match self.wait_where(&[expect], SETTING_TIMEOUT, answers) {
            Ok(p) => match parse(&p) {
                Ok(v) => Ok(Some(v)),
                Err(e) => {
                    debug!(cmd = packet.cmd, %e, "setting not readable");
                    Ok(None)
                }
            },
            Err(DeviceError::Timeout(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Send a setter and require a positive reply.
    fn set(&mut self, packet: &Packet, expect: u8, what: &str) -> Result<(), DeviceError> {
        let reply = self.exchange(packet, expect)?;
        let accepted = match response::ok(&reply, expect) {
            Ok(v) => v,
            Err(ParseError::NotSupported) => {
                return Err(DeviceError::Unavailable(format!(
                    "this printer does not support changing {what}"
                )));
            }
            Err(e) => return Err(parse_err(e)),
        };
        if accepted {
            Ok(())
        } else {
            Err(DeviceError::Printer {
                message: format!("the printer rejected the {what} change"),
                hint: "check the value is supported by this model".into(),
            })
        }
    }

    fn resolve_task(&self, model: &Model) -> Result<PrintTask, DeviceError> {
        match model.task.as_str() {
            "auto" if self.protocol >= ProtocolVersion(4) => Ok(PrintTask::D110mV4),
            "auto" => Ok(PrintTask::B1),
            name => PrintTask::from_name(name).ok_or_else(|| {
                DeviceError::Unavailable(format!(
                    "print task '{name}' for {} is not known",
                    model.name
                ))
            }),
        }
    }

    /// The planes this printer prints of a job with `planes`. Red dots go to the black
    /// plane when the printer or its task has no second colour. Gray maps are used by
    /// every task that can send them, because no printer reports whether it prints gray
    /// levels.
    fn color_mode(&self, planes: PlaneKind, task: PrintTask) -> ColorMode {
        match planes {
            PlaneKind::Red if self.color && task.supports(ColorMode::TwoColor) => {
                ColorMode::TwoColor
            }
            PlaneKind::Gray if task.supports(ColorMode::Gray) => ColorMode::Gray,
            PlaneKind::Red | PlaneKind::Gray | PlaneKind::None => ColorMode::Single,
        }
    }

    /// Orient and fit `page` for the head, with the planes of `color`.
    fn prepare(
        &self,
        page: &PrintPage,
        color: ColorMode,
        model: &Model,
    ) -> Result<Prepared, DeviceError> {
        let fit = |b: &Bitmap1| prepare_for_head(b, model);
        let missing =
            |plane: &str| DeviceError::Other(format!("a page of the job has no {plane} plane"));
        Ok(match (color, &page.plane) {
            (ColorMode::TwoColor, PagePlane::Red(red)) => {
                Prepared::TwoColor(fit(&page.bitmap), fit(red))
            }
            (ColorMode::TwoColor, _) => return Err(missing("red")),
            (ColorMode::Gray, PagePlane::Gray(gray)) => {
                Prepared::Gray(prepare_gray_for_head(gray, model))
            }
            (ColorMode::Gray, _) => return Err(missing("gray")),
            (ColorMode::Single | ColorMode::Alt, PagePlane::Red(red)) => {
                Prepared::Mono(fit(&union(&page.bitmap, red)))
            }
            (ColorMode::Single | ColorMode::Alt, _) => Prepared::Mono(fit(&page.bitmap)),
        })
    }

    /// Ask the job for page `index` and build its steps.
    fn page_steps(
        &self,
        job: &PrintRequest,
        plan: &JobPlan,
        index: usize,
        color: ColorMode,
        model: &Model,
    ) -> Result<Vec<Step>, DeviceError> {
        fn view(b: &Bitmap1) -> Result<RasterView<'_>, RasterError> {
            RasterView::new(b.width(), b.height(), b.stride(), b.data())
        }
        let other = |e: RasterError| DeviceError::Other(e.to_string());
        let prepared = self.prepare(&*job.pages.page(index)?, color, model)?;
        let page = match &prepared {
            Prepared::Mono(b) => Page::Mono(view(b).map_err(other)?),
            Prepared::TwoColor(black, red) => Page::TwoColor {
                black: view(black).map_err(other)?,
                red: view(red).map_err(other)?,
            },
            Prepared::Gray(g) => {
                Page::Gray(GrayView::new(g.width(), g.height(), g.data()).map_err(other)?)
            }
        };
        plan.page(index, &page)
            .map_err(|e| DeviceError::Other(e.to_string()))
    }

    /// Run a whole step program.
    #[cfg(test)]
    fn run_steps(
        &mut self,
        steps: &[Step],
        control: &JobControl,
        total: u32,
    ) -> Result<u32, DeviceError> {
        let mut run = Run::new(has_wait(steps));
        self.page_index = 0;
        self.run(&mut run, steps, control, total)?;
        Ok(run.printed)
    }

    /// Run the next `steps` of a job.
    fn run(
        &mut self,
        run: &mut Run,
        steps: &[Step],
        control: &JobControl,
        total: u32,
    ) -> Result<(), DeviceError> {
        let gap = self.transport.packet_gap();
        for step in steps {
            if run.at_boundary && control.is_cancelled() {
                return Err(DeviceError::Cancelled);
            }
            run.at_boundary = matches!(
                step,
                Step::Exchange { packet, .. }
                    if packet.cmd == cmd::PRINT_START || packet.cmd == cmd::PAGE_END
            );
            match step {
                Step::Send(p) => {
                    self.send(p)?;
                    if !gap.is_zero() {
                        std::thread::sleep(gap);
                    }
                }
                Step::Exchange {
                    packet,
                    expect,
                    retry,
                } => {
                    let (max, delay) = match retry {
                        Retry::Once => (1, 0),
                        Retry::UntilTrue { max, delay_ms } => (u32::from(*max), *delay_ms),
                    };
                    let attempts = max.max(1);
                    let mut ok = false;
                    for attempt in 1..=attempts {
                        let reply = self.exchange(packet, *expect)?;
                        if response::ok(&reply, *expect).map_err(parse_err)? {
                            ok = true;
                            break;
                        }
                        // No wait after the last attempt: the job fails right away.
                        if attempt < attempts {
                            // A false reply means the printer is still busy (protocol.md
                            // §5.4): a cancelled job stops waiting for it, before the
                            // delay or else before the next attempt.
                            if control.is_cancelled() {
                                return Err(DeviceError::Cancelled);
                            }
                            std::thread::sleep(Duration::from_millis(u64::from(delay)));
                            if control.is_cancelled() {
                                return Err(DeviceError::Cancelled);
                            }
                        }
                    }
                    if !ok {
                        return Err(DeviceError::Printer {
                            message: format!("command 0x{:02X} rejected", packet.cmd),
                            hint: "check labels and lid, then retry".into(),
                        });
                    }
                    if !run.counted && packet.cmd == cmd::PAGE_END {
                        run.printed += 1;
                        control.set_progress(run.printed, total);
                    }
                }
                Step::Sync { packet, expect } => {
                    let reply = self.exchange(packet, *expect)?;
                    response::check(&reply, *expect).map_err(parse_err)?;
                }
                Step::WaitPageIndex {
                    total_pages,
                    stall_timeout_ms,
                } => {
                    let stall = Duration::from_millis(u64::from(*stall_timeout_ms));
                    let mut page = self.page_index;
                    // Only a higher index is progress: a printer that repeats the same
                    // index still stalls.
                    let mut last_progress = Instant::now();
                    while page < *total_pages {
                        if control.is_cancelled() {
                            return Err(DeviceError::Cancelled);
                        }
                        let stalled = || {
                            DeviceError::Timeout(format!(
                                "printing stalled at page {page} of {total_pages}"
                            ))
                        };
                        let left = stall
                            .checked_sub(last_progress.elapsed())
                            .filter(|left| !left.is_zero())
                            .ok_or_else(stalled)?;
                        let reply =
                            self.wait_for(&[cmd::PAGE_INDEX], left)
                                .map_err(|e| match e {
                                    DeviceError::Timeout(_) => stalled(),
                                    other => other,
                                })?;
                        response::check(&reply, cmd::PAGE_INDEX).map_err(parse_err)?;
                        if self.page_index > page {
                            page = self.page_index;
                            last_progress = Instant::now();
                            control.set_progress(u32::from(page), total);
                        }
                    }
                    run.printed = u32::from(page);
                }
                Step::WaitPages {
                    total_pages,
                    interval_ms,
                    stall_timeout_ms,
                } => {
                    // A change of the page counter or of either in-page percentage is
                    // progress (protocol.md §5.4): a long label takes longer than the
                    // stall time-out to finish one page.
                    let stall = Duration::from_millis(u64::from(*stall_timeout_ms));
                    let mut wait = PageWait::new(stall, Instant::now());
                    loop {
                        let reply =
                            self.exchange(&request::print_status(), cmd::PRINT_STATUS_RESP)?;
                        let st = response::print_status(&reply).map_err(parse_err)?;
                        if let Some(e) = st.error {
                            return Err(status_error(e));
                        }
                        if st.page != wait.last.0 {
                            control.set_progress(u32::from(st.page), total);
                        }
                        let state = (st.page, st.print_percent, st.feed_percent);
                        wait.update(state, Instant::now());
                        if control.is_cancelled() && st.page < *total_pages {
                            return Err(DeviceError::Cancelled);
                        }
                        if st.page >= *total_pages {
                            run.printed = u32::from(st.page);
                            break;
                        }
                        if wait.stalled(Instant::now()) {
                            return Err(DeviceError::Timeout(format!(
                                "printing stalled at page {} of {total_pages}",
                                st.page
                            )));
                        }
                        std::thread::sleep(Duration::from_millis(u64::from(*interval_ms)));
                    }
                }
            }
        }
        Ok(())
    }
}

impl NiimbotDriver {
    /// Best effort after a failed or cancelled job: leave the printer idle and ready for the
    /// next command (protocol.md §5.1, §11). Errors are dropped, the job's own error is the
    /// one reported; a lost connection ends the cleanup.
    fn run_cleanup(&mut self, steps: &[Step]) {
        let gap = self.transport.packet_gap();
        for step in steps {
            let result = match step {
                Step::Send(p) => self.send(p).map(|()| {
                    if !gap.is_zero() {
                        std::thread::sleep(gap);
                    }
                }),
                Step::Exchange { packet, expect, .. } | Step::Sync { packet, expect } => {
                    self.exchange(packet, *expect).map(|_| ())
                }
                Step::WaitPages { .. } | Step::WaitPageIndex { .. } => Ok(()),
            };
            if let Err(DeviceError::Disconnected) = result {
                return;
            }
        }
    }
}

impl Driver for NiimbotDriver {
    fn connect(&mut self) -> Result<Identity, DeviceError> {
        self.drain_input();
        let mut result = None;
        for attempt in 0..CONNECT_ATTEMPTS {
            match self.exchange(&request::connect(), cmd::CONNECT_RESP) {
                Ok(p) => {
                    result = Some(response::connect_result(&p).map_err(parse_err)?);
                    break;
                }
                Err(DeviceError::Timeout(_)) => debug!(attempt, "connect timeout, retrying"),
                Err(e) => return Err(e),
            }
        }
        let result =
            result.ok_or_else(|| DeviceError::Timeout("printer did not answer Connect".into()))?;
        self.color = false;
        self.protocol = match result {
            ConnectResult::ConnectedQueryVersion => {
                let p = self.exchange(&request::status_data(), cmd::STATUS_DATA_RESP)?;
                let (version, color) = response::status_data(&p).map_err(parse_err)?;
                self.color = color;
                version
            }
            ConnectResult::ConnectedV1 => ProtocolVersion(1),
            ConnectResult::ConnectedLegacy => ProtocolVersion(0),
            ConnectResult::Disconnected => {
                return Err(DeviceError::Unavailable(
                    "printer refused the connection".into(),
                ));
            }
            ConnectResult::FirmwareError => {
                return Err(DeviceError::Printer {
                    message: "firmware error".into(),
                    hint: "power-cycle the printer".into(),
                });
            }
            ConnectResult::Other(n) => ProtocolVersion(n),
        };
        let info = request::printer_info(InfoType::ModelId);
        let reply = self.exchange(&info, InfoType::ModelId.response_cmd())?;
        let code = response::model_id(&reply).map_err(parse_err)?;
        self.model_code = Some(code);
        // Some codes are shared (512: D11 and Hi-NB-D11): the name decides between them.
        self.model = self
            .fallback_model
            .clone()
            .filter(|m| m.model_codes.contains(&code))
            .or_else(|| Registry::builtin().by_code("niimbot", code).cloned())
            .or_else(|| self.fallback_model.clone());
        debug!(code, protocol = self.protocol.0, model = ?self.model.as_ref().map(|m| &m.id), "connected");
        // Best effort: older firmware may not answer these.
        let firmware = self.try_read(
            &request::printer_info(InfoType::Firmware),
            InfoType::Firmware.response_cmd(),
            |p| response::version(p, InfoType::Firmware),
        )?;
        let hardware = self.try_read(
            &request::printer_info(InfoType::Hardware),
            InfoType::Hardware.response_cmd(),
            |p| response::version(p, InfoType::Hardware),
        )?;
        let serial = self.try_read(
            &request::printer_info(InfoType::Serial),
            InfoType::Serial.response_cmd(),
            response::serial,
        )?;
        Ok(Identity {
            name: self.transport.info().name.clone(),
            model: self.model.clone(),
            protocol: Some(self.protocol.0),
            firmware,
            hardware,
            serial: serial.filter(|s| !s.is_empty()),
        })
    }

    fn status(&mut self) -> Result<DeviceStatus, DeviceError> {
        let kind = if self.protocol >= ProtocolVersion(3) {
            HeartbeatType::Advanced2
        } else {
            HeartbeatType::Advanced1
        };
        let inverted = self.model_code.is_some_and(|c| LID_INVERTED.contains(&c));
        // A reply left over from an earlier request must not shift every later answer.
        self.drain_input();
        self.send(&request::heartbeat(kind))?;
        // For a type 4 request Labely accepts D9 or the type 1 reply DD (protocol.md §9).
        let reply = self.wait_for(kind.accepted_replies(), REPLY_TIMEOUT)?;
        let hb = response::heartbeat(&reply, inverted).map_err(parse_err)?;
        let paper = if self.model.as_ref().is_none_or(|m| m.rfid) {
            match self.exchange(&request::rfid_info(), cmd::RFID_INFO_RESP) {
                Ok(p) => response::rfid_info(&p).ok().flatten().map(|r| PaperInfo {
                    barcode: r.barcode,
                    serial: r.serial,
                    total: u32::from(r.total),
                    used: u32::from(r.used),
                    media: media_from_code(r.label_type),
                }),
                Err(DeviceError::Disconnected) => return Err(DeviceError::Disconnected),
                Err(_) => None,
            }
        } else {
            None
        };
        Ok(DeviceStatus {
            battery_percent: hb.battery_percent,
            lid_closed: hb.lid_closed,
            paper_present: hb.paper_present,
            paper,
        })
    }

    fn print(
        &mut self,
        job: &PrintRequest,
        control: &JobControl,
    ) -> Result<PrintReport, DeviceError> {
        let started = Instant::now();
        let model = self.model.clone().ok_or_else(|| {
            DeviceError::Unavailable("unknown printer model; connect first".into())
        })?;
        let task = self.resolve_task(&model)?;
        let density = job.density.clamp(model.density.min, model.density.max);
        let color = self.color_mode(job.pages.planes(), task);
        let settings = JobSettings {
            density,
            label_type: label_type(job.media),
            copies: job.copies.max(1),
            half_cut: match job.cut {
                Some(CutMode::Half) => Some(true),
                Some(CutMode::None) => Some(false),
                Some(CutMode::Partial | CutMode::Full) | None => None,
            },
            ..JobSettings::default()
        };
        let count = job.pages.count();
        let plan = JobPlan::new(task, &settings, color, count)
            .map_err(|e| DeviceError::Other(e.to_string()))?;
        let end = plan.end();
        // The first page before anything is sent: a job that cannot be printed at all
        // leaves the printer alone.
        let first = self.page_steps(job, &plan, 0, color, &model)?;
        self.drain_input();
        let total = u32::from(plan.total_pages());
        control.set_progress(0, total);
        let mut run = Run::new(has_wait(&end));
        self.page_index = 0;
        self.in_job = true;
        let printed = (|| {
            self.run(&mut run, &plan.start(), control, total)?;
            control.start_page();
            self.run(&mut run, &first, control, total)?;
            drop(first);
            // The other pages one at a time, each asked for when the one before it is
            // out and the job is not cancelled.
            for index in 1..count {
                if control.is_cancelled() {
                    return Err(DeviceError::Cancelled);
                }
                let steps = self.page_steps(job, &plan, index, color, &model)?;
                self.run(&mut run, &steps, control, total)?;
            }
            self.run(&mut run, &end, control, total)?;
            Ok(run.printed)
        })();
        // The cleanup and every later command skip a late PrintStatus reply unread.
        self.in_job = false;
        if printed.is_err() {
            self.run_cleanup(&job::cleanup(task));
        }
        Ok(PrintReport {
            pages_printed: printed?,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    fn calibrate(&mut self, media: MediaType) -> Result<(), DeviceError> {
        self.drain_input();
        self.send(&request::calibrate(label_type(media)))?;
        let reply = self.wait_for(&[cmd::CALIBRATE_RESP], CALIBRATE_TIMEOUT)?;
        match response::check(&reply, cmd::CALIBRATE_RESP) {
            Ok(p) => {
                debug!(payload = ?p.payload, "calibration done");
                Ok(())
            }
            Err(ParseError::NotSupported) => Err(DeviceError::Unavailable(
                "this printer does not support calibration".into(),
            )),
            Err(e) => Err(parse_err(e)),
        }
    }

    fn settings(&mut self) -> Result<DeviceSettings, DeviceError> {
        self.drain_input();
        let auto_off_level = self.try_read(
            &request::printer_info(InfoType::AutoOff),
            InfoType::AutoOff.response_cmd(),
            response::auto_off,
        )?;
        // Both sounds answer with 0x68: byte 1 is taken to be the kind, so the late
        // reply for one sound is not read as the other's (protocol.md §2, 58/68 row).
        let mut sound = |kind| {
            self.try_read_where(
                &request::sound_get(kind),
                cmd::SOUND_RESP,
                |p| response::sound_answers(p, kind),
                |p| response::sound(p, kind),
            )
        };
        let sound_power = sound(SoundKind::Power)?;
        let sound_bluetooth = sound(SoundKind::Bluetooth)?;
        Ok(DeviceSettings {
            auto_off_level: auto_off_level.filter(|l| request::AUTO_OFF_LEVELS.contains(l)),
            sound_power,
            sound_bluetooth,
        })
    }

    fn set_settings(&mut self, patch: &DeviceSettings) -> Result<(), DeviceError> {
        self.drain_input();
        if let Some(level) = patch.auto_off_level {
            if !request::AUTO_OFF_LEVELS.contains(&level) {
                return Err(DeviceError::Other(format!(
                    "auto-off level {level} is not 1–4"
                )));
            }
            self.set(
                &request::set_auto_off(level),
                cmd::SET_AUTO_OFF_RESP,
                "the auto-off time",
            )?;
        }
        for (kind, value) in [
            (SoundKind::Power, patch.sound_power),
            (SoundKind::Bluetooth, patch.sound_bluetooth),
        ] {
            if let Some(on) = value {
                self.send(&request::sound_set(kind, on))?;
                let reply = self.wait_where(&[cmd::SOUND_RESP], REPLY_TIMEOUT, |p| {
                    response::sound_answers(p, kind)
                })?;
                match response::check(&reply, cmd::SOUND_RESP) {
                    Ok(_) => {}
                    Err(ParseError::NotSupported) => {
                        return Err(DeviceError::Unavailable(
                            "this printer does not support sound settings".into(),
                        ));
                    }
                    Err(e) => return Err(parse_err(e)),
                }
            }
        }
        Ok(())
    }

    fn close(&mut self) {
        self.transport.close();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::driver::tests::Flood;
    use crate::sim::{SimConfig, Simulator};

    /// The steps of a one-page B21 Pro job, with a short poll interval and stall time-out.
    fn steps_with_short_stall(bitmap: &Bitmap1) -> Vec<Step> {
        let view = RasterView::new(
            bitmap.width(),
            bitmap.height(),
            bitmap.stride(),
            bitmap.data(),
        )
        .unwrap();
        let mut steps = job::build_pages(
            PrintTask::D110mV4,
            &JobSettings::default(),
            &[Page::Mono(view)],
        )
        .unwrap();
        for step in &mut steps {
            if let Step::WaitPages {
                interval_ms,
                stall_timeout_ms,
                ..
            } = step
            {
                *interval_ms = 50;
                *stall_timeout_ms = 400;
            }
        }
        steps
    }

    fn connect(page_polls: u16) -> NiimbotDriver {
        let mut cfg = SimConfig::b21_pro();
        cfg.page_polls = page_polls;
        let (_sim, transport) = Simulator::start(cfg);
        let mut drv = NiimbotDriver::new(Box::new(transport));
        drv.connect().unwrap();
        drv
    }

    /// A driver on a bare link, with `replies` already sent by the printer.
    fn with_replies(replies: &[(u8, &[u8])]) -> NiimbotDriver {
        let (host, peer) = labely_transport::memory::MemoryTransport::pair("raw", 128);
        for (cmd, payload) in replies {
            let packet = Packet::new(*cmd, payload.to_vec()).unwrap();
            peer.tx.send(packet.encode()).unwrap();
        }
        // The link stays open for the test: the peer is never dropped.
        std::mem::forget(peer);
        NiimbotDriver::new(Box::new(host))
    }

    const SHORT: Duration = Duration::from_millis(200);

    // protocol.md §1: the late reply of another command is skipped, not taken as the answer.
    #[test]
    fn wait_skips_the_late_reply_of_another_command() {
        let mut drv = with_replies(&[
            (cmd::HEARTBEAT_ADV1, &[0; 13]),
            (cmd::SOUND_RESP, &[2, 2, 1]),
            (cmd::RFID_INFO_RESP, &[0]),
        ]);
        let reply = drv.wait_for(&[cmd::RFID_INFO_RESP], SHORT).unwrap();
        assert_eq!(reply.cmd, cmd::RFID_INFO_RESP);
        // Nothing but skipped packets: the wait times out and names the expected reply.
        let mut drv = with_replies(&[(cmd::HEARTBEAT_ADV1, &[0; 13])]);
        assert_eq!(
            drv.wait_for(&[cmd::HEARTBEAT_ADV2], SHORT),
            Err(DeviceError::Timeout("no reply 0xD9".into()))
        );
    }

    // The start of a frame whose end never came must not swallow the next reply.
    #[test]
    fn drain_drops_a_truncated_frame() {
        let (host, peer) = labely_transport::memory::MemoryTransport::pair("raw", 128);
        let mut drv = NiimbotDriver::new(Box::new(host));
        peer.tx.send(vec![0x55, 0x55, 0xD9, 0x14, 0x00]).unwrap();
        drv.drain_input();
        let reply = Packet::new(cmd::RFID_INFO_RESP, vec![0]).unwrap();
        peer.tx.send(reply.encode()).unwrap();
        assert_eq!(drv.wait_for(&[cmd::RFID_INFO_RESP], SHORT), Ok(reply));
    }

    #[test]
    fn drain_stops_on_a_link_that_never_goes_quiet() {
        let (flood, reads) = Flood::new(1024, Duration::ZERO);
        NiimbotDriver::new(Box::new(flood)).drain_input();
        assert!(reads.load(Ordering::Relaxed) < Flood::READS);
    }

    #[test]
    fn wait_takes_any_accepted_command_and_the_generic_replies() {
        let accept = HeartbeatType::Advanced2.accepted_replies();
        for code in [cmd::HEARTBEAT_ADV2, cmd::HEARTBEAT_ADV1] {
            let mut drv = with_replies(&[(cmd::RFID_INFO_RESP, &[0]), (code, &[0; 13])]);
            assert_eq!(drv.wait_for(accept, SHORT).unwrap().cmd, code);
        }
        for code in [cmd::ERROR, cmd::NOT_SUPPORTED] {
            let mut drv = with_replies(&[(code, &[1]), (cmd::HEARTBEAT_ADV2, &[0; 9])]);
            assert_eq!(drv.wait_for(accept, SHORT).unwrap().cmd, code);
        }
    }

    // protocol.md §1: a sound reply for the other kind is a late reply, and is skipped.
    #[test]
    fn wait_matches_a_sound_reply_by_its_kind() {
        let mut drv = with_replies(&[(cmd::SOUND_RESP, &[2, 2, 0]), (cmd::SOUND_RESP, &[2, 1, 1])]);
        let kind = SoundKind::Bluetooth;
        let reply = drv
            .wait_where(&[cmd::SOUND_RESP], SHORT, |p| {
                response::sound_answers(p, kind)
            })
            .unwrap();
        assert_eq!(response::sound(&reply, kind), Ok(true));
    }

    // An unsolicited page index is recorded while another reply is awaited.
    #[test]
    fn wait_records_a_page_index_on_the_way() {
        let mut drv = with_replies(&[(cmd::PAGE_INDEX, &[0, 3]), (cmd::PAGE_END_RESP, &[1])]);
        let reply = drv.wait_for(&[cmd::PAGE_END_RESP], SHORT).unwrap();
        assert_eq!((reply.cmd, drv.page_index), (cmd::PAGE_END_RESP, 3));
    }

    // protocol.md §5.4: a page whose print percentage still moves is not stalled, however
    // long it takes. Here the page takes about 1 s, the stall time-out is 0.4 s.
    #[test]
    fn a_page_that_still_advances_is_not_stalled() {
        let mut drv = connect(20);
        let steps = steps_with_short_stall(&Bitmap1::new(64, 8));
        let printed = drv.run_steps(&steps, &JobControl::new(), 1);
        assert_eq!(printed, Ok(1));
    }

    // Issue #285: values that go up and down restarted the stall timer for ever.
    #[test]
    fn a_page_that_never_gets_done_stalls_but_a_long_job_does_not() {
        let start = Instant::now();
        let stall = Duration::from_secs(10);
        let poll = Duration::from_secs(5);
        let mut wait = PageWait::new(stall, start);
        let mut now = start;
        while !wait.stalled(now) {
            assert!(now - start <= PAGE_DEADLINE + poll, "never stalls");
            now += poll;
            let tick = (now - start).as_secs() / poll.as_secs();
            // The counter goes back and forth too.
            wait.update(((tick % 2) as u16, (tick % 3) as u8, 0), now);
        }
        assert!(now - start > PAGE_DEADLINE);

        // 100 pages of 10 minutes each, the percentages starting again on every page.
        let mut wait = PageWait::new(stall, start);
        let mut now = start;
        for page in 0..100u16 {
            for tick in 0..120u8 {
                now += poll;
                wait.update((page, tick.min(100), tick), now);
                assert!(!wait.stalled(now), "page {page}, tick {tick}");
            }
        }
        assert!(wait.stalled(now + stall + poll));
    }

    #[test]
    fn a_page_without_progress_stalls() {
        // So many polls per page that the percentage stays 0 for the whole test.
        let mut drv = connect(u16::MAX);
        let steps = steps_with_short_stall(&Bitmap1::new(64, 8));
        let err = drv.run_steps(&steps, &JobControl::new(), 1).unwrap_err();
        assert_eq!(
            err,
            DeviceError::Timeout("printing stalled at page 0 of 1".into())
        );
    }
}
