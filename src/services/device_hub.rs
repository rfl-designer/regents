use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use std::time::Duration;

use regents_protocol::channel::ServerMessage;
use regents_protocol::inventory::Inventory;
use tokio::sync::{mpsc, oneshot};

const BUFFER: usize = 256;

/// The daemon connections of this process, one per `Device`.
#[derive(Clone, Default)]
pub struct DeviceHub {
    entries: Arc<Mutex<HashMap<i64, HubEntry>>>,
    next_id: Arc<AtomicU64>,
    inventory_waiters: Arc<Mutex<HashMap<i64, Vec<oneshot::Sender<Inventory>>>>>,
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

    pub fn is_current(&self, device_id: i64, connection_id: u64) -> bool {
        self.entries()
            .get(&device_id)
            .is_some_and(|entry| entry.id == connection_id)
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

    /// Asks the daemon for a fresh inventory and waits up to `timeout` for the answer. `None` at once without a
    /// connection, and after the timeout without an answer.
    pub async fn refresh_inventory(&self, device_id: i64, timeout: Duration) -> Option<Inventory> {
        let (sender, answer) = oneshot::channel();
        {
            let mut waiters = self.waiters();
            let queue = waiters.entry(device_id).or_default();
            queue.retain(|waiter| !waiter.is_closed());
            queue.push(sender);
        }
        if !self.send(device_id, ServerMessage::InventoryRefresh) {
            return None;
        }

        tokio::time::timeout(timeout, answer).await.ok()?.ok()
    }

    /// Wakes every `refresh_inventory` that waits for this `Device`.
    pub fn inventory_received(&self, device_id: i64, inventory: &Inventory) {
        let waiting = self.waiters().remove(&device_id).unwrap_or_default();
        for waiter in waiting {
            let _ = waiter.send(inventory.clone());
        }
    }

    pub fn connected_device_ids(&self) -> Vec<i64> {
        self.entries().keys().copied().collect()
    }

    fn waiters(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Vec<oneshot::Sender<Inventory>>>> {
        self.inventory_waiters
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<i64, HubEntry>> {
        self.entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
