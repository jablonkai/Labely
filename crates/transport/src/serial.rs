//! USB CDC-ACM serial transport (protocol.md §3.2). Framing is identical to BLE.

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::time::{Duration, Instant};

use serialport::{DataBits, FlowControl, Parity, SerialPort, SerialPortType, StopBits};

use crate::{Discovered, Transport, TransportError, TransportInfo, TransportKind};

/// Default baud rate (OSS clients; docs/printers.md). CDC-ACM usually ignores it.
pub const DEFAULT_BAUD: u32 = 115_200;
/// Vendor baud rate, to try if the default does not answer (ADR-0010).
pub const ALT_BAUD: u32 = 230_400;

/// Bytes per write call. CDC-ACM has no meaningful packet limit; this just bounds writes.
const SERIAL_MTU: usize = 4096;
/// Per-read timeout of the OS port; `recv` loops over it until its own deadline.
const READ_SLICE: Duration = Duration::from_millis(20);
/// How long the printer may accept no bytes, for example while it heats or feeds, before
/// `send` gives up.
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

/// List USB serial ports. Never fails just because nothing is plugged in.
pub fn list() -> Result<Vec<Discovered>, TransportError> {
    let ports = serialport::available_ports().map_err(|e| TransportError::Io(e.into()))?;
    let mut out = Vec::new();
    for p in ports {
        let SerialPortType::UsbPort(usb) = p.port_type else {
            continue;
        };
        // macOS lists each device twice; the callout device (`/dev/cu.*`) is the one to open.
        if cfg!(target_os = "macos") && p.port_name.starts_with("/dev/tty.") {
            continue;
        }
        out.push(Discovered {
            info: TransportInfo {
                kind: TransportKind::Serial,
                name: usb_name(
                    usb.product.as_deref(),
                    usb.manufacturer.as_deref(),
                    usb.vid,
                    usb.pid,
                ),
                address: p.port_name,
            },
            rssi: None,
            services: Vec::new(),
        });
    }
    Ok(out)
}

fn clean(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|s| !s.is_empty())
}

/// Display name for a USB port: `"<product> [vid:pid]"`, falling back to the manufacturer.
pub fn usb_name(product: Option<&str>, manufacturer: Option<&str>, vid: u16, pid: u16) -> String {
    let label = clean(product)
        .or(clean(manufacturer))
        .unwrap_or("USB serial");
    format!("{label} [{vid:04x}:{pid:04x}]")
}

/// Open `path` at `baud`, 8N1, no flow control.
pub fn open(path: &str, baud: u32) -> Result<SerialTransport, TransportError> {
    let port = serialport::new(path, baud)
        .data_bits(DataBits::Eight)
        .parity(Parity::None)
        .stop_bits(StopBits::One)
        .flow_control(FlowControl::None)
        .timeout(READ_SLICE)
        .open()
        .map_err(|e| match e.kind() {
            serialport::ErrorKind::NoDevice => TransportError::NotFound(path.to_owned()),
            _ => TransportError::Io(e.into()),
        })?;
    let info = TransportInfo {
        kind: TransportKind::Serial,
        address: path.to_owned(),
        name: path.rsplit('/').next().unwrap_or(path).to_owned(),
    };
    Ok(SerialTransport {
        info,
        port: Some(port),
        write_timeout: WRITE_TIMEOUT,
    })
}

/// An open serial port.
pub struct SerialTransport {
    info: TransportInfo,
    port: Option<Box<dyn SerialPort>>,
    write_timeout: Duration,
}

impl fmt::Debug for SerialTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SerialTransport")
            .field("info", &self.info)
            .field("open", &self.port.is_some())
            .finish()
    }
}

fn map_io(e: std::io::Error) -> TransportError {
    match e.kind() {
        ErrorKind::BrokenPipe | ErrorKind::NotConnected | ErrorKind::UnexpectedEof => {
            TransportError::Disconnected
        }
        _ => TransportError::Io(e),
    }
}

/// Write all of `bytes`, failing once the port has accepted nothing for `timeout`.
fn write_all(port: &mut dyn SerialPort, bytes: &[u8], timeout: Duration) -> std::io::Result<()> {
    let mut rest = bytes;
    let mut progress = Instant::now();
    while !rest.is_empty() {
        match port.write(&rest[..rest.len().min(SERIAL_MTU)]) {
            // Windows reports a write timeout as a short or empty write.
            Ok(0) => {}
            Ok(n) => {
                rest = &rest[n..];
                progress = Instant::now();
                continue;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
        if progress.elapsed() >= timeout {
            return Err(ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

impl Transport for SerialTransport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), TransportError> {
        let port = self.port.as_mut().ok_or(TransportError::Disconnected)?;
        // The port has one timeout for both directions; `recv` sets its own.
        port.set_timeout(self.write_timeout)
            .map_err(|e| map_io(e.into()))?;
        write_all(port.as_mut(), bytes, self.write_timeout).map_err(map_io)?;
        port.flush().map_err(map_io)
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, TransportError> {
        let port = self.port.as_mut().ok_or(TransportError::Disconnected)?;
        if timeout.is_zero() && port.bytes_to_read().map_err(|e| map_io(e.into()))? == 0 {
            return Ok(None);
        }
        port.set_timeout(READ_SLICE).map_err(|e| map_io(e.into()))?;
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 4096];
        loop {
            match port.read(&mut buf) {
                Ok(0) => {}
                Ok(n) => return Ok(Some(buf[..n].to_vec())),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(map_io(e)),
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }

    fn mtu(&self) -> usize {
        SERIAL_MTU
    }

    fn info(&self) -> &TransportInfo {
        &self.info
    }

    fn close(&mut self) {
        self.port = None;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io;
    use std::sync::{Arc, Mutex, MutexGuard};

    use serialport::{ClearBuffer, Result as PortResult};

    use super::*;

    #[derive(Default)]
    struct Port {
        timeout: Duration,
        /// Results of the next writes, each after a pause; then everything is accepted.
        writes: VecDeque<(Duration, io::Result<usize>)>,
        written: Vec<u8>,
        write_timeouts: Vec<Duration>,
        input: Vec<u8>,
        read_timeouts: Vec<Duration>,
    }

    #[derive(Clone, Default)]
    struct FakePort(Arc<Mutex<Port>>);

    impl FakePort {
        fn lock(&self) -> MutexGuard<'_, Port> {
            self.0.lock().unwrap()
        }

        fn transport(&self, write_timeout: Duration) -> SerialTransport {
            self.lock().timeout = READ_SLICE;
            SerialTransport {
                info: TransportInfo {
                    kind: TransportKind::Serial,
                    address: "fake".into(),
                    name: "fake".into(),
                },
                port: Some(Box::new(self.clone())),
                write_timeout,
            }
        }

        fn script(&self, writes: impl IntoIterator<Item = io::Result<usize>>) {
            self.lock()
                .writes
                .extend(writes.into_iter().map(|w| (Duration::ZERO, w)));
        }
    }

    impl Read for FakePort {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut p = self.lock();
            let timeout = p.timeout;
            p.read_timeouts.push(timeout);
            if p.input.is_empty() {
                std::thread::sleep(timeout);
                return Err(ErrorKind::TimedOut.into());
            }
            let n = p.input.len().min(buf.len());
            buf[..n].copy_from_slice(&p.input[..n]);
            p.input.drain(..n);
            Ok(n)
        }
    }

    impl Write for FakePort {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let mut p = self.lock();
            let timeout = p.timeout;
            p.write_timeouts.push(timeout);
            let (pause, result) = p
                .writes
                .pop_front()
                .unwrap_or((Duration::ZERO, Ok(buf.len())));
            std::thread::sleep(pause);
            let n = result?.min(buf.len());
            p.written.extend_from_slice(&buf[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[rustfmt::skip]
    impl SerialPort for FakePort {
        fn name(&self) -> Option<String> { None }
        fn baud_rate(&self) -> PortResult<u32> { Ok(DEFAULT_BAUD) }
        fn data_bits(&self) -> PortResult<DataBits> { Ok(DataBits::Eight) }
        fn flow_control(&self) -> PortResult<FlowControl> { Ok(FlowControl::None) }
        fn parity(&self) -> PortResult<Parity> { Ok(Parity::None) }
        fn stop_bits(&self) -> PortResult<StopBits> { Ok(StopBits::One) }
        fn timeout(&self) -> Duration { self.lock().timeout }
        fn set_baud_rate(&mut self, _: u32) -> PortResult<()> { Ok(()) }
        fn set_data_bits(&mut self, _: DataBits) -> PortResult<()> { Ok(()) }
        fn set_flow_control(&mut self, _: FlowControl) -> PortResult<()> { Ok(()) }
        fn set_parity(&mut self, _: Parity) -> PortResult<()> { Ok(()) }
        fn set_stop_bits(&mut self, _: StopBits) -> PortResult<()> { Ok(()) }
        fn set_timeout(&mut self, timeout: Duration) -> PortResult<()> {
            self.lock().timeout = timeout;
            Ok(())
        }
        fn write_request_to_send(&mut self, _: bool) -> PortResult<()> { Ok(()) }
        fn write_data_terminal_ready(&mut self, _: bool) -> PortResult<()> { Ok(()) }
        fn read_clear_to_send(&mut self) -> PortResult<bool> { Ok(true) }
        fn read_data_set_ready(&mut self) -> PortResult<bool> { Ok(true) }
        fn read_ring_indicator(&mut self) -> PortResult<bool> { Ok(false) }
        fn read_carrier_detect(&mut self) -> PortResult<bool> { Ok(true) }
        fn bytes_to_read(&self) -> PortResult<u32> { Ok(self.lock().input.len() as u32) }
        fn bytes_to_write(&self) -> PortResult<u32> { Ok(0) }
        fn clear(&self, _: ClearBuffer) -> PortResult<()> { Ok(()) }
        fn try_clone(&self) -> PortResult<Box<dyn SerialPort>> { Ok(Box::new(self.clone())) }
        fn set_break(&self) -> PortResult<()> { Ok(()) }
        fn clear_break(&self) -> PortResult<()> { Ok(()) }
    }

    #[test]
    fn send_survives_a_stalling_printer() {
        let port = FakePort::default();
        port.script([
            Err(ErrorKind::TimedOut.into()),
            Ok(1000),
            Ok(0),
            Err(ErrorKind::WouldBlock.into()),
            Err(ErrorKind::Interrupted.into()),
            Ok(7),
            Err(ErrorKind::TimedOut.into()),
        ]);
        let data: Vec<u8> = (0..10_000u32).map(|i| i as u8).collect();
        let mut t = port.transport(WRITE_TIMEOUT);
        t.send(&data).unwrap();
        assert_eq!(port.lock().written, data);
        assert!(
            port.lock()
                .write_timeouts
                .iter()
                .all(|&t| t == WRITE_TIMEOUT)
        );

        port.lock().input = vec![1, 2];
        assert_eq!(
            t.recv(Duration::from_secs(1)).unwrap().as_deref(),
            Some(&[1u8, 2][..])
        );
        assert_eq!(port.lock().read_timeouts, [READ_SLICE]);
    }

    #[test]
    fn send_gives_up_without_progress() {
        let port = FakePort::default();
        port.script((0..10_000).map(|_| Err(ErrorKind::TimedOut.into())));
        let err = port
            .transport(Duration::from_millis(50))
            .send(&[0; 10])
            .unwrap_err();
        assert!(
            matches!(&err, TransportError::Io(e) if e.kind() == ErrorKind::TimedOut),
            "{err:?}"
        );
        assert!(port.lock().written.is_empty());
    }

    #[test]
    fn progress_restarts_the_write_deadline() {
        let port = FakePort::default();
        let pause = Duration::from_millis(150);
        for _ in 0..4 {
            port.lock().writes.push_back((pause, Ok(1)));
        }
        port.script([Err(ErrorKind::TimedOut.into())]);
        port.transport(Duration::from_millis(500))
            .send(&[0; 10])
            .unwrap();
        assert_eq!(port.lock().written.len(), 10);
    }

    #[test]
    fn send_to_an_unplugged_port_fails_at_once() {
        let port = FakePort::default();
        port.script([Err(ErrorKind::BrokenPipe.into())]);
        let err = port.transport(WRITE_TIMEOUT).send(&[0; 10]).unwrap_err();
        assert!(matches!(err, TransportError::Disconnected), "{err:?}");
        assert_eq!(port.lock().write_timeouts.len(), 1);
    }

    #[test]
    fn zero_timeout_recv_does_not_wait() {
        let port = FakePort::default();
        let mut t = port.transport(WRITE_TIMEOUT);
        assert_eq!(t.recv(Duration::ZERO).unwrap(), None);
        assert!(port.lock().read_timeouts.is_empty());
        port.lock().input = vec![7];
        assert_eq!(t.recv(Duration::ZERO).unwrap(), Some(vec![7]));
    }

    /// The same calls on a real terminal device.
    #[cfg(unix)]
    #[test]
    fn pseudo_terminal_round_trip() {
        let (mut printer, port) = serialport::TTYPort::pair().unwrap();
        printer.set_timeout(Duration::from_secs(10)).unwrap();
        let mut t = FakePort::default().transport(WRITE_TIMEOUT);
        t.port = Some(Box::new(port));
        assert_eq!(t.recv(Duration::ZERO).unwrap(), None);

        let data: Vec<u8> = (0..20_000u32).map(|i| i as u8).collect();
        let len = data.len();
        let reader = std::thread::spawn(move || {
            let mut got = Vec::new();
            let mut buf = [0; 1024];
            while got.len() < len {
                std::thread::sleep(Duration::from_millis(30));
                let n = printer.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
            }
            printer.write_all(b"ok").unwrap();
            (printer, got)
        });
        t.send(&data).unwrap();
        let (_printer, got) = reader.join().unwrap();
        assert_eq!(got, data);
        assert_eq!(
            t.recv(Duration::from_secs(10)).unwrap().as_deref(),
            Some(&b"ok"[..])
        );
    }

    #[test]
    fn list_does_not_fail_without_devices() {
        let ports = list().unwrap();
        for p in &ports {
            assert_eq!(p.info.kind, TransportKind::Serial);
            assert!(p.info.name.contains('['));
        }
    }

    #[test]
    fn names() {
        assert_eq!(
            usb_name(Some("B21 Pro"), Some("NIIMBOT"), 0x3513, 2),
            "B21 Pro [3513:0002]"
        );
        assert_eq!(
            usb_name(Some(" "), Some("NIIMBOT"), 1, 2),
            "NIIMBOT [0001:0002]"
        );
        assert_eq!(
            usb_name(None, None, 0xabcd, 0xef01),
            "USB serial [abcd:ef01]"
        );
    }

    #[test]
    fn open_missing_port_errors() {
        assert!(open("/dev/labely-does-not-exist", DEFAULT_BAUD).is_err());
    }
}
