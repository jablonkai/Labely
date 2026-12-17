//! The shell's BLE stack as UniFFI foreign traits, adapted to
//! [`labely_transport::callback`] (ADR-0006, ADR-0025).

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use labely_transport::callback::{NativeBleHost, NativeLink, NotifySink};
use labely_transport::{Discovered, TransportError, TransportInfo, TransportKind};

use crate::events::{Event, EventTx};

/// A BLE failure reported by the shell. Fields are `detail`, since Kotlin exceptions already
/// have `message`.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum BleError {
    /// Bluetooth cannot be used, for a cause other than the next two.
    #[error("bluetooth unavailable: {detail}")]
    Unavailable { detail: String },
    /// Bluetooth is switched off: the error's `reason` is `bluetooth_off`.
    #[error("bluetooth unavailable: {detail}")]
    PoweredOff { detail: String },
    /// The app lacks the Bluetooth permission: `bluetooth_permission`.
    #[error("bluetooth unavailable: {detail}")]
    PermissionDenied { detail: String },
    /// No such device, or it went away.
    #[error("device not found: {detail}")]
    NotFound { detail: String },
    /// Any other GATT or platform error.
    #[error("{detail}")]
    Failed { detail: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for BleError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { detail: e.reason }
    }
}

impl From<BleError> for TransportError {
    fn from(e: BleError) -> Self {
        match e {
            BleError::Unavailable { detail } => TransportError::Bluetooth(detail),
            BleError::PoweredOff { detail } => TransportError::BluetoothOff(detail),
            BleError::PermissionDenied { detail } => TransportError::BluetoothPermission(detail),
            BleError::NotFound { detail } => TransportError::NotFound(detail),
            BleError::Failed { detail } => TransportError::Other(detail),
        }
    }
}

/// A peripheral found by [`NativeBle::scan`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct BleDevice {
    /// Platform id: the MAC address on Android, the peripheral UUID on iOS.
    pub id: String,
    /// Advertised name.
    pub name: String,
    pub rssi: Option<i16>,
}

/// The shell's BLE stack.
#[uniffi::export(with_foreign)]
pub trait NativeBle: Send + Sync {
    /// Scan for `timeout_ms`, returning devices whose advertised name starts with one of
    /// `name_prefixes` (all devices when empty).
    fn scan(&self, timeout_ms: u64, name_prefixes: Vec<String>)
    -> Result<Vec<BleDevice>, BleError>;

    /// Connect to `id`, discover the printer's GATT service, enable notifications and
    /// negotiate the MTU. Every notification goes to `sink.push`, and a dropped link to
    /// `sink.disconnected`.
    fn connect(
        &self,
        id: String,
        sink: Arc<BleNotifySink>,
    ) -> Result<Arc<dyn NativeBleLink>, BleError>;
}

/// One connected printer link, implemented by the shell.
#[uniffi::export(with_foreign)]
pub trait NativeBleLink: Send + Sync {
    /// Write one chunk of at most `mtu()` bytes (write-without-response, queued in order).
    fn write(&self, bytes: Vec<u8>) -> Result<(), BleError>;
    /// Maximum write payload: negotiated ATT MTU − 3.
    fn mtu(&self) -> u32;
    /// Advertised name of the connected device.
    fn name(&self) -> String;
    /// Disconnect. Called once. (Not `close`, which Kotlin's `AutoCloseable` already uses.)
    fn disconnect(&self);
}

/// Life of one link. Only a drop while `LIVE` is a lost link, and it is reported once: not
/// after the engine closed the link and not for a connect that failed.
#[derive(Debug, Default)]
struct LinkState(AtomicU8);

impl LinkState {
    const OPENING: u8 = 0;
    const LIVE: u8 = 1;
    const ENDED: u8 = 2;

    /// The shell connected the link. `false` when it has dropped already.
    fn connected(&self) -> bool {
        self.0
            .compare_exchange(
                Self::OPENING,
                Self::LIVE,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    /// The link dropped or is being closed. `true` when it was live until now.
    fn end(&self) -> bool {
        self.0.swap(Self::ENDED, Ordering::AcqRel) == Self::LIVE
    }
}

/// Where the shell delivers notifications of a connected link.
#[derive(Debug, uniffi::Object)]
pub struct BleNotifySink {
    sink: NotifySink,
    /// Hub address of the link (`ble:<id>[?model=<id>]`), for the lost-link event.
    address: String,
    /// The hub's id of the connection, so the event cannot hit a later one.
    conn_id: u64,
    state: Arc<LinkState>,
    events: EventTx,
}

#[uniffi::export]
impl BleNotifySink {
    /// Bytes of one notification.
    pub fn push(&self, bytes: Vec<u8>) {
        self.sink.push(bytes);
    }

    /// The link dropped.
    pub fn disconnected(&self) {
        // Before the sink: a command that sees the drop closes the link, which would hide it.
        if self.state.end() {
            // A send error only means the engine is gone.
            let _ = self.events.send(Event::Lost {
                address: self.address.clone(),
                conn_id: self.conn_id,
            });
        }
        self.sink.disconnected();
    }
}

/// [`NativeBleHost`] over the foreign [`NativeBle`].
pub(crate) struct Host {
    ble: Arc<dyn NativeBle>,
    events: EventTx,
}

impl Host {
    pub(crate) fn new(ble: Arc<dyn NativeBle>, events: EventTx) -> Self {
        Self { ble, events }
    }
}

struct Link {
    link: Arc<dyn NativeBleLink>,
    state: Arc<LinkState>,
}

impl NativeLink for Link {
    fn write(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.link.write(bytes).map_err(|e| e.to_string())
    }

    fn mtu(&self) -> u32 {
        self.link.mtu()
    }

    fn close(&self) {
        self.state.end();
        self.link.disconnect();
    }
}

impl NativeBleHost for Host {
    fn scan(
        &self,
        timeout: Duration,
        name_prefixes: &[String],
    ) -> Result<Vec<Discovered>, TransportError> {
        let ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
        Ok(self
            .ble
            .scan(ms, name_prefixes.to_vec())?
            .into_iter()
            .map(|d| Discovered {
                info: TransportInfo {
                    kind: TransportKind::Ble,
                    address: d.id,
                    name: d.name,
                },
                rssi: d.rssi,
                services: Vec::new(),
            })
            .collect())
    }

    fn connect(
        &self,
        address: &str,
        hub_address: &str,
        conn_id: u64,
        sink: NotifySink,
    ) -> Result<(Arc<dyn NativeLink>, String), TransportError> {
        let state = Arc::new(LinkState::default());
        let sink = Arc::new(BleNotifySink {
            sink,
            address: hub_address.to_owned(),
            conn_id,
            state: Arc::clone(&state),
            events: self.events.clone(),
        });
        let link = self.ble.connect(address.to_owned(), sink)?;
        // Not every driver talks to the printer on connect and would notice the drop.
        if !state.connected() {
            link.disconnect();
            return Err(TransportError::Disconnected);
        }
        let name = link.name();
        Ok((Arc::new(Link { link, state }), name))
    }
}
