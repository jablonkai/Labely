//! Printer and job state pushed to the shell instead of polling (ADR-0031).
//!
//! Every source (the print queue, the device commands, a dropped BLE link) only sends an
//! [`Event`] down a channel. One dispatcher thread per engine calls the shell's
//! [`DeviceEvents`], so a callback may call back into the engine without deadlocking it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use labely_core::DeviceHub;
use labely_core::jobs::JobInfo;
use serde_json::{Value, json};

/// Receives printer and job changes. Implemented by the shell and set with
/// [`crate::LabelyEngine::set_events`]. Calls come on one engine thread, in order. They must
/// not throw.
#[uniffi::export(with_foreign)]
pub trait DeviceEvents: Send + Sync {
    /// A job was queued, started, printed a page, finished or was cancelled. `job_json` is
    /// the `job.get` result.
    fn job_changed(&self, job_json: String);

    /// A printer connected, disconnected, dropped its link, or reported its status.
    /// `event_json` is `{"address", "connected", "device"?, "status"?, "lost"?}`: `device`
    /// after `device.connect`, `status` after `device.status`, `lost: true` when the link
    /// dropped without `device.disconnect`.
    fn device_changed(&self, event_json: String);
}

pub(crate) enum Event {
    Job(Box<JobInfo>),
    Device(Value),
    /// The BLE link of hub connection `conn_id` at `address` dropped.
    Lost {
        address: String,
        conn_id: u64,
    },
}

pub(crate) type Listener = Arc<Mutex<Option<Arc<dyn DeviceEvents>>>>;

/// Start the dispatcher. It ends when every sender is gone, i.e. with the engine.
pub(crate) fn spawn(
    rx: Receiver<Event>,
    listener: Listener,
    hub: Weak<dyn DeviceHub>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("labely-events".into())
        .spawn(move || {
            for ev in rx {
                deliver(ev, &listener, &hub);
            }
        })
        .map(drop)
}

fn deliver(ev: Event, listener: &Listener, hub: &Weak<dyn DeviceHub>) {
    let (job, device) = match ev {
        Event::Job(info) => match serde_json::to_string(&info) {
            Ok(s) => (Some(s), None),
            Err(_) => return,
        },
        Event::Device(v) => {
            if hub.upgrade().is_some_and(|hub| is_stale(&v, &*hub)) {
                return;
            }
            (None, Some(v.to_string()))
        }
        Event::Lost { address, conn_id } => {
            // Forget the dead connection, so the next device.connect opens a new link.
            // A print running on it cannot hold this up. When the printer has reconnected
            // meanwhile, the address is not lost and the shell is not told so.
            if let Some(hub) = hub.upgrade()
                && !hub.evict(&address, conn_id)
            {
                return;
            }
            let v = json!({"address": address, "connected": false, "lost": true});
            (None, Some(v.to_string()))
        }
    };
    let Some(l) = listener
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    else {
        return;
    };
    // A failing shell callback must not stop later events.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(j) = job {
            l.job_changed(j);
        }
        if let Some(d) = device {
            l.device_changed(d);
        }
    }));
}

/// Whether the hub no longer agrees with a device event. Commands on several threads send
/// their events after they ran, so a connect and a disconnect may be queued in the wrong
/// order. The hub changes before the event is sent, so the event of the latest change always
/// agrees, or a later one is still to come.
fn is_stale(ev: &Value, hub: &dyn DeviceHub) -> bool {
    let connected = hub.connected().iter().any(|d| ev["address"] == d.address);
    ev["connected"] != connected
}

/// The device event a successful command result implies, if any.
pub(crate) fn from_command(id: &str, result: &Value) -> Option<Value> {
    let address = result.get("address")?.clone();
    match id {
        "device.connect" => Some(json!({"address": address, "connected": true, "device": result})),
        "device.disconnect" => Some(json!({"address": address, "connected": false})),
        "device.status" => Some(json!({
            "address": address,
            "connected": true,
            "status": result.get("status")?,
        })),
        _ => None,
    }
}

/// A sender the print queue's observer and the BLE sinks can share.
pub(crate) type EventTx = Sender<Event>;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Seen(Mutex<Vec<bool>>);

    impl DeviceEvents for Seen {
        fn job_changed(&self, _: String) {}
        fn device_changed(&self, event_json: String) {
            let v: Value = serde_json::from_str(&event_json).unwrap();
            self.0
                .lock()
                .unwrap()
                .push(v["connected"].as_bool().unwrap());
        }
    }

    /// Issue #270: the events of concurrent commands may be queued in the wrong order; the
    /// last one delivered still says what the hub says.
    #[test]
    fn events_in_the_wrong_order_do_not_leave_a_stale_state() {
        let hub = labely_printers::default_services().devices;
        let seen = Arc::new(Seen::default());
        let listener: Listener = Arc::new(Mutex::new(Some(seen.clone())));
        let address = "sim:niimbot.b21_pro";
        let event = |id: &str| {
            let result = json!({"address": address, "status": {}});
            Event::Device(from_command(id, &result).unwrap())
        };
        let deliver_all = |ids: &[&str]| {
            for id in ids {
                deliver(event(id), &listener, &Arc::downgrade(&hub));
            }
            std::mem::take(&mut *seen.0.lock().unwrap())
        };

        // Connected, then disconnected.
        let late = ["device.disconnect", "device.connect", "device.status"];
        assert_eq!(deliver_all(&late), [false]);

        // Disconnected, then connected again.
        hub.connect(address).unwrap();
        let late = ["device.connect", "device.disconnect"];
        assert_eq!(deliver_all(&late), [true]);
        assert_eq!(deliver_all(&["device.status"]), [true]);
        hub.disconnect(address).unwrap();
    }
}
