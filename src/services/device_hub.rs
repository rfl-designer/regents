use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use regents_protocol::channel::ServerMessage;
use tokio::sync::mpsc;

const BUFFER: usize = 256;

/// The daemon connections of this process, one per `Device`.
#[derive(Clone, Default)]
pub struct DeviceHub {
    entries: Arc<Mutex<HashMap<i64, HubEntry>>>,
    next_id: Arc<AtomicU64>,
}

struct HubEntry {
    id: u64,
    sender: mpsc::Sender<ServerMessage>,
}

pub struct HubConnection {
    pub id: u64,
    pub receiver: mpsc::Receiver<ServerMessage>,
}

impl DeviceHub {
    /// Replaces the connection of the `Device`: the old `sender` drops, and the old loop ends.
    pub fn connect(&self, device_id: i64) -> HubConnection {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel(BUFFER);
        self.entries().insert(device_id, HubEntry { id, sender });

        HubConnection { id, receiver }
    }

    /// `false` without a connection or with a full buffer.
    pub fn send(&self, device_id: i64, message: ServerMessage) -> bool {
        self.entries()
            .get(&device_id)
            .is_some_and(|entry| entry.sender.try_send(message).is_ok())
    }

    /// The loop of the connection delivers the queued messages and then ends.
    pub fn close(&self, device_id: i64) {
        self.entries().remove(&device_id);
    }

    /// `true` when the connection was still the current one.
    pub fn remove(&self, device_id: i64, connection_id: u64) -> bool {
        let mut entries = self.entries();
        let current = entries.get(&device_id).is_some_and(|entry| entry.id == connection_id);
        if current {
            entries.remove(&device_id);
        }

        current
    }

    pub fn connected_device_ids(&self) -> Vec<i64> {
        self.entries().keys().copied().collect()
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<i64, HubEntry>> {
        self.entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
