//! Raw TCP transport: the "port 9100" socket of network label printers
//! (docs/protocol-languages.md §7).

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv6Addr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::{Transport, TransportError, TransportInfo, TransportKind};

/// Port used when the address names none.
pub const DEFAULT_PORT: u16 = 9100;

/// Bytes per write. TCP does its own segmenting; this only bounds one `write` call.
const CHUNK: usize = 4096;

/// A connected TCP socket.
#[derive(Debug)]
pub struct TcpTransport {
    info: TransportInfo,
    stream: TcpStream,
    open: bool,
}

/// `host`, `host:port`, `[v6]` or `[v6]:port` with the default port filled in. A bare IPv6
/// address gets its brackets. A port that is not a number from 1 to 65535 is an error, and so
/// is a missing host.
fn with_port(address: &str) -> Result<String, TransportError> {
    let bad = |what: &str| TransportError::NotFound(format!("{address}: {what}"));
    let (host, port) = if let Some(rest) = address.strip_prefix('[') {
        let (v6, tail) = rest.split_once(']').ok_or_else(|| bad("missing ']'"))?;
        let port = match tail.strip_prefix(':') {
            Some(port) => Some(port),
            None if tail.is_empty() => None,
            None => return Err(bad("expected ':port' after ']'")),
        };
        (format!("[{v6}]"), port)
    } else if address.parse::<Ipv6Addr>().is_ok() {
        // A bare IPv6 address has colons but no port.
        (format!("[{address}]"), None)
    } else {
        match address.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port)),
            None => (address.to_owned(), None),
        }
    };
    if host.is_empty() || host == "[]" {
        return Err(bad("no host"));
    }
    let port = match port {
        Some(port) => port
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| bad("the port must be a number from 1 to 65535"))?,
        None => DEFAULT_PORT,
    };
    Ok(format!("{host}:{port}"))
}

/// Whether the socket is gone after an error of this kind. A peer that was switched off can
/// also show up as a timeout or an unreachable host. On Windows `TimedOut` is the socket's own
/// read or write timeout, which says nothing about the link; Unix reports that one as
/// `WouldBlock`.
fn is_drop(kind: ErrorKind) -> bool {
    match kind {
        ErrorKind::BrokenPipe
        | ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::NotConnected
        | ErrorKind::UnexpectedEof
        | ErrorKind::HostUnreachable
        | ErrorKind::NetworkUnreachable
        | ErrorKind::NetworkDown => true,
        ErrorKind::TimedOut => !cfg!(windows),
        _ => false,
    }
}

/// Connect and set the options every connection needs.
fn connect(addr: &SocketAddr, timeout: Duration) -> std::io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(addr, timeout)?;
    // Small status queries should not wait for more data.
    let _ = stream.set_nodelay(true);
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    Ok(stream)
}

/// Connect to `address` (`host[:port]`, port 9100 by default). All resolved addresses together
/// get `timeout`: each may use an equal share of what is left, so one that does not answer
/// cannot keep the next from being tried.
pub fn open(address: &str, timeout: Duration) -> Result<TcpTransport, TransportError> {
    let target = with_port(address)?;
    let addrs: Vec<SocketAddr> = target
        .to_socket_addrs()
        .map_err(|e| TransportError::NotFound(format!("{target}: {e}")))?
        .collect();
    let deadline = Instant::now() + timeout;
    let mut last = None;
    for (addr, left) in addrs.iter().zip((1..=addrs.len() as u32).rev()) {
        // `connect_timeout` refuses a zero timeout.
        let share = (deadline.saturating_duration_since(Instant::now()) / left)
            .max(Duration::from_millis(1));
        match connect(addr, share) {
            Ok(stream) => {
                return Ok(TcpTransport {
                    info: TransportInfo {
                        kind: TransportKind::Tcp,
                        address: target.clone(),
                        name: target,
                    },
                    stream,
                    open: true,
                });
            }
            Err(e) => last = Some(e),
        }
    }
    Err(match last {
        Some(e) => TransportError::NotFound(format!("{target}: {e}")),
        None => TransportError::NotFound(format!("{target}: no address")),
    })
}

impl TcpTransport {
    /// Map a socket error, and mark the transport closed when the connection is gone.
    fn map_io(&mut self, e: std::io::Error) -> TransportError {
        if is_drop(e.kind()) {
            self.open = false;
            TransportError::Disconnected
        } else {
            TransportError::Io(e)
        }
    }
}

impl Transport for TcpTransport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), TransportError> {
        if !self.open {
            return Err(TransportError::Disconnected);
        }
        self.stream
            .write_all(bytes)
            .and_then(|()| self.stream.flush())
            .map_err(|e| self.map_io(e))
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, TransportError> {
        if !self.open {
            return Err(TransportError::Disconnected);
        }
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; CHUNK];
        loop {
            // A zero read timeout means "block for ever" to the socket API.
            let left = deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1));
            match self.stream.set_read_timeout(Some(left)) {
                Ok(()) => {}
                // macOS refuses options on a socket the peer has reset. Reading it does not
                // block, and returns what is left or the reason.
                Err(e) if e.kind() == ErrorKind::InvalidInput => {}
                Err(e) => return Err(self.map_io(e)),
            }
            return match self.stream.read(&mut buf) {
                Ok(0) => {
                    self.open = false;
                    Err(TransportError::Disconnected)
                }
                Ok(n) => Ok(Some(buf[..n].to_vec())),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if is_drop(e.kind()) => Err(self.map_io(e)),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    Ok(None)
                }
                Err(e) => Err(e.into()),
            };
        }
    }

    fn mtu(&self) -> usize {
        CHUNK
    }

    fn info(&self) -> &TransportInfo {
        &self.info
    }

    fn close(&mut self) {
        if self.open {
            let _ = self.stream.shutdown(Shutdown::Both);
            self.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn default_port() {
        let ok = |address: &str| with_port(address).unwrap();
        assert_eq!(ok("printer.local"), "printer.local:9100");
        assert_eq!(ok("10.0.0.5:6101"), "10.0.0.5:6101");
        assert_eq!(ok("[::1]:6101"), "[::1]:6101");
        assert_eq!(ok("[::1]"), "[::1]:9100");
        // A bare IPv6 address is bracketed, not given a ninth group.
        assert_eq!(ok("fe80::1"), "[fe80::1]:9100");
        assert_eq!(ok("::1"), "[::1]:9100");
    }

    #[test]
    fn bad_addresses_are_named() {
        for address in [
            "",
            ":9100",
            "[]:9100",
            "printer:port",
            "printer:99999",
            "printer:0",
            "printer:",
            "[::1",
            "[::1]9100",
        ] {
            let err = with_port(address).unwrap_err();
            assert!(
                matches!(&err, TransportError::NotFound(m) if m.starts_with(address)),
                "{address}: {err}"
            );
            assert!(matches!(
                open(address, Duration::from_millis(50)),
                Err(TransportError::NotFound(_))
            ));
        }
    }

    #[test]
    fn talks_over_ipv6_without_brackets_in_the_host() {
        let Ok(listener) = TcpListener::bind("[::1]:0") else {
            return; // no IPv6 loopback on this machine
        };
        let port = listener.local_addr().unwrap().port();
        let t = open(&format!("[::1]:{port}"), Duration::from_secs(5)).unwrap();
        assert_eq!(t.info().uri(), format!("tcp:[::1]:{port}"));
    }

    #[test]
    fn talks_to_a_local_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 3];
            s.read_exact(&mut buf).unwrap();
            s.write_all(&[buf[2], buf[1], buf[0]]).unwrap();
        });
        let mut t = open(&format!("127.0.0.1:{port}"), Duration::from_secs(5)).unwrap();
        assert_eq!(t.info().uri(), format!("tcp:127.0.0.1:{port}"));
        assert_eq!(t.recv(Duration::from_millis(20)).unwrap(), None);
        t.send(&[1, 2, 3]).unwrap();
        assert_eq!(t.recv(Duration::from_secs(5)).unwrap(), Some(vec![3, 2, 1]));
        server.join().unwrap();
        // The peer closed the socket.
        assert!(matches!(
            t.recv(Duration::from_secs(5)),
            Err(TransportError::Disconnected)
        ));
        t.close();
        assert!(matches!(t.send(&[0]), Err(TransportError::Disconnected)));
    }

    /// A transport whose peer closed with unread data, which resets the connection.
    fn reset_by_peer() -> TcpTransport {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut t = open(&format!("127.0.0.1:{port}"), Duration::from_secs(5)).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        t.send(&[0; 64]).unwrap();
        peer.read_exact(&mut [0]).unwrap();
        t
    }

    #[test]
    fn send_to_a_reset_socket_is_disconnected() {
        let mut t = reset_by_peer();
        // The first writes can still succeed until the reset has arrived.
        let deadline = Instant::now() + Duration::from_secs(10);
        let err = loop {
            if let Err(e) = t.send(&[0; 64]) {
                break e;
            }
            assert!(Instant::now() < deadline, "send never failed");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(matches!(err, TransportError::Disconnected), "{err:?}");
        assert!(!t.open);
        assert!(matches!(
            t.recv(Duration::from_secs(5)),
            Err(TransportError::Disconnected)
        ));
    }

    #[test]
    fn recv_from_a_reset_socket_is_disconnected() {
        let mut t = reset_by_peer();
        let err = t.recv(Duration::from_secs(10)).unwrap_err();
        assert!(matches!(err, TransportError::Disconnected), "{err:?}");
        assert!(!t.open);
        assert!(matches!(t.send(&[0]), Err(TransportError::Disconnected)));
    }

    #[test]
    fn only_a_lost_connection_closes_the_transport() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let address = format!("127.0.0.1:{port}");
        for (kind, dropped) in [
            (ErrorKind::BrokenPipe, true),
            (ErrorKind::ConnectionReset, true),
            (ErrorKind::ConnectionAborted, true),
            (ErrorKind::NotConnected, true),
            (ErrorKind::UnexpectedEof, true),
            (ErrorKind::HostUnreachable, true),
            (ErrorKind::TimedOut, !cfg!(windows)),
            (ErrorKind::WouldBlock, false),
            (ErrorKind::PermissionDenied, false),
        ] {
            let mut t = open(&address, Duration::from_secs(5)).unwrap();
            let err = t.map_io(kind.into());
            assert_eq!(
                matches!(err, TransportError::Disconnected),
                dropped,
                "{kind:?}"
            );
            assert_eq!(t.open, !dropped, "{kind:?}");
        }
    }

    #[test]
    fn refused_connection_is_not_found() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        assert!(matches!(
            open(&format!("127.0.0.1:{port}"), Duration::from_secs(2)),
            Err(TransportError::NotFound(_))
        ));
    }
}
