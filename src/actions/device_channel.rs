use std::time::Duration;

use laravel::container::Inject;
use laravel::db::{self, Json};
use laravel::model::update;
use laravel::task;
use laravel::time::{Timestamp, ToSpan};
use regents_protocol::PROTOCOL_VERSION;
use regents_protocol::channel::{DaemonMessage, DeviceRef, Hello, ServerMessage};
use regents_protocol::inventory::Inventory;
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};

use crate::actions::approvals;
use crate::actions::attachments;
use crate::actions::device_grants::active_workspace_ids;
use crate::actions::devices::device_recipients;
use crate::actions::mcp_gateway::{self, Origin};
use crate::actions::messages::recipient_user_ids;
use crate::actions::runs::{
    LiveRuns, apply, dispatch, flush, interrupt_away, reconcile, reject, release_held_and_dispatch, saved_sequences,
};
use crate::actions::task_worktrees;
use crate::events::DeviceUpdated;
use crate::models::{Channel, Device, DeviceState, Run};
use crate::services::device_hub::{DeviceHub, HubConnection};
use crate::services::workspace_stream::{StreamEnvelope, WorkspaceStream};

const SAVE_TICK: Duration = Duration::from_secs(1);
/// The `Attachment`s that one connection sends at the same time, so a daemon cannot make the server hold many 25 MB files.
const TRANSFERS: usize = 4;

pub struct Presence {
    pub ping_every: Duration,
    pub pong_timeout: Duration,
    pub hello_timeout: Duration,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            ping_every: Duration::from_secs(15),
            pong_timeout: Duration::from_secs(45),
            hello_timeout: Duration::from_secs(10),
        }
    }
}

/// The two ends of the daemon connection. The socket task of the handler (or the fake daemon of the tests) holds the other ends.
pub struct DaemonLink {
    pub incoming: mpsc::Receiver<DaemonMessage>,
    pub outgoing: mpsc::Sender<ServerMessage>,
}

/// The tasks that send `Attachment`s on one connection. They end with it.
#[derive(Default)]
struct Transfers(Vec<tokio::task::JoinHandle<()>>);

impl Transfers {
    fn is_full(&mut self) -> bool {
        self.0.retain(|transfer| !transfer.is_finished());

        self.0.len() >= TRANSFERS
    }
}

impl Drop for Transfers {
    fn drop(&mut self) {
        self.0.iter().for_each(tokio::task::JoinHandle::abort);
    }
}

/// Runs the connection of one daemon until either side ends it. Ending the function closes the link.
pub async fn serve(device: Device, mut link: DaemonLink, presence: Presence) -> laravel::Result<()> {
    let Some(hello) = receive_hello(&mut link, presence.hello_timeout).await else {
        return Ok(());
    };

    if !hello.protocol.is_compatible_with(&PROTOCOL_VERSION) {
        mark_outdated(device.id).await?;
        let _ = link.outgoing.try_send(ServerMessage::Incompatible {
            expected: PROTOCOL_VERSION,
        });

        return Ok(());
    }

    // A `Run` that a `dispatch` starts after this instant already went to the new connection, so `reconcile` leaves it out.
    let hello_at: Timestamp = laravel::now().into();
    let hub = laravel::resolve::<DeviceHub>().await?;
    // The hub knows the connection before the `Device` is `Online`, so the presence tick never sees an `Online` `Device` without one.
    let mut connection = hub.connect(device.id);
    let connection_id = connection.id;

    let outcome = converse(&device, hello, hello_at, &hub, &mut connection, &mut link, &presence).await;
    let closing = disconnected(&hub, device.id, connection_id).await;

    outcome.and(closing)
}

/// Takes every `Online` `Device` that has no connection in this process `Offline`.
pub async fn device_presence(hub: Inject<DeviceHub>) -> laravel::Result<()> {
    let started: Timestamp = laravel::now().into();
    let connected = hub.connected_device_ids();
    let online = Device::query()
        .filter(Device::state.eq(DeviceState::Online))
        .order_by(Device::id)
        .get()
        .await?;

    for device in online.into_iter().filter(|device| !connected.contains(&device.id)) {
        let went_offline = db::transaction(async |_| {
            let mut device = lock(device.id).await?;
            let reconnected = device.last_connected_at.is_some_and(|at| at >= started);
            if device.state != DeviceState::Online || reconnected {
                return Ok(false);
            }
            update!(device {
                state: DeviceState::Offline,
                offline_since: laravel::now(),
            })
            .await?;
            publish(&device).await?;

            Ok(true)
        })
        .await?;
        if went_offline {
            dispatch(device.id).await?;
        }
    }

    interrupt_away().await
}

async fn receive_hello(link: &mut DaemonLink, limit: Duration) -> Option<Hello> {
    match timeout(limit, link.incoming.recv()).await {
        Ok(Some(DaemonMessage::Hello(hello))) => Some(hello),
        Ok(Some(other)) => {
            tracing::warn!(?other, "the daemon sent a message before its hello");
            None
        }
        Ok(None) => None,
        Err(_) => {
            tracing::warn!("the daemon sent no hello in time");
            None
        }
    }
}

async fn converse(
    device: &Device,
    hello: Hello,
    hello_at: Timestamp,
    hub: &DeviceHub,
    connection: &mut HubConnection,
    link: &mut DaemonLink,
    presence: &Presence,
) -> laravel::Result<()> {
    let device_id = device.id;
    let claimed = hello.runs.clone();
    let pending = hello.approvals.clone();
    let Some((device_ref, lost)) = admit(device_id, hello, hello_at).await? else {
        let _ = link.outgoing.try_send(ServerMessage::Revoked);

        return Ok(());
    };
    let welcome = ServerMessage::Welcome {
        device: device_ref,
        runs: saved_sequences(device_id, &claimed).await?,
    };
    if link.outgoing.try_send(welcome).is_err() {
        return Ok(());
    }
    for run_id in lost {
        if link.outgoing.try_send(ServerMessage::RunStop { run_id }).is_err() {
            return Ok(());
        }
    }
    for decision in approvals::decided_for(device_id, &pending).await? {
        if link.outgoing.try_send(decision).is_err() {
            return Ok(());
        }
    }
    release_held_and_dispatch(device_id).await?;
    task_worktrees::send_pending(device_id).await?;

    let stream = laravel::resolve::<WorkspaceStream>().await?;
    let mut live = LiveRuns::default();
    let mut transfers = Transfers::default();
    let mut uploads = attachments::Uploads::default();
    let mut ping = interval_at(Instant::now() + presence.ping_every, presence.ping_every);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut save = interval_at(Instant::now() + SAVE_TICK, SAVE_TICK);
    save.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_pong = Instant::now();

    loop {
        tokio::select! {
            message = link.incoming.recv() => match message {
                None => return Ok(()),
                Some(DaemonMessage::Pong) => last_pong = Instant::now(),
                Some(DaemonMessage::Inventory { inventory }) => {
                    record_inventory(device_id, &inventory).await?;
                    hub.inventory_received(device_id, &inventory);
                }
                Some(DaemonMessage::Event { run_id, sequence, event }) => {
                    let applied = apply(device, &mut live, run_id, sequence, event).await?;
                    if let Some((run, data)) = applied.delta {
                        publish_delta(&stream, &run, data).await;
                    }
                    if let Some(sequence) = applied.ack
                        && link.outgoing.try_send(ServerMessage::Ack { run_id, sequence }).is_err()
                    {
                        return Ok(());
                    }
                }
                Some(DaemonMessage::RunRejected { run_id, reason, detail }) => {
                    live.forget(run_id);
                    reject(device, run_id, reason, detail).await?;
                }
                Some(DaemonMessage::McpRequest { run_id, request_id, method, params }) => {
                    // A call may wait minutes for an approval, so it never runs inside the loop of the connection.
                    let origin = Origin { device_id, connection_id: connection.id };
                    let part = params["name"]
                        .as_str()
                        .and_then(|name| live.open_tool(run_id, &format!("mcp__regents__{name}")));
                    task::spawn(async move {
                        if let Err(error) = mcp_gateway::answer(origin, run_id, request_id, part, method, params).await {
                            tracing::error!(%error, run_id, "the gateway failed");
                        }
                    });
                }
                Some(DaemonMessage::AttachmentRequest { run_id, attachment_id }) => {
                    let origin = Origin { device_id, connection_id: connection.id };
                    let outgoing = link.outgoing.clone();
                    if transfers.is_full() {
                        let _ = outgoing.try_send(ServerMessage::AttachmentFailed { run_id, attachment_id });
                        continue;
                    }
                    // Sending 25 MB takes many pieces, so it never runs inside the loop of the connection.
                    transfers.0.push(task::spawn(async move {
                        if let Err(error) = attachments::deliver(origin, run_id, attachment_id, outgoing).await {
                            tracing::error!(%error, run_id, attachment_id, "couldn't send an attachment");
                        }
                    }));
                }
                Some(DaemonMessage::AttachmentUpload { run_id, upload_id, name, index, last, data }) => {
                    let origin = Origin { device_id, connection_id: connection.id };
                    let piece = attachments::UploadPiece { run_id, upload_id, name, index, last, data };
                    if let Some(reply) = attachments::receive(origin, &mut uploads, piece).await
                        && link.outgoing.try_send(reply).is_err()
                    {
                        return Ok(());
                    }
                }
                Some(DaemonMessage::WorktreeRemoval { task_id, generation, kept }) => {
                    task_worktrees::answered(device, task_id, generation, kept).await?;
                }
                Some(other) => tracing::warn!(?other, "the daemon sent a message the server ignores"),
            },
            message = connection.receiver.recv() => match message {
                Some(message) => {
                    if link.outgoing.try_send(message).is_err() {
                        return Ok(());
                    }
                }
                None => return Ok(()),
            },
            _ = save.tick() => {
                for (run_id, sequence) in flush(&mut live).await? {
                    if link.outgoing.try_send(ServerMessage::Ack { run_id, sequence }).is_err() {
                        return Ok(());
                    }
                }
            }
            _ = ping.tick() => {
                if last_pong.elapsed() > presence.pong_timeout || link.outgoing.try_send(ServerMessage::Ping).is_err() {
                    return Ok(());
                }
            }
        }
    }
}

/// Publishes one event of a `Run` to the streams that have its `Channel` open. A failure or a slow Redis only closes those
/// streams: they reconnect and reload the projection, and the `Run` goes on.
async fn publish_delta(stream: &WorkspaceStream, run: &Run, data: serde_json::Value) {
    let envelope = match delta_envelope(run, data).await {
        Ok(envelope) => envelope,
        Err(error) => {
            tracing::error!(%error, run_id = run.id, "couldn't address run.delta");
            return;
        }
    };

    match task::timeout(300.milliseconds(), stream.publish(&envelope)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, run_id = run.id, "couldn't publish run.delta"),
        Err(_) => {
            tracing::warn!(run_id = run.id, "run.delta took too long to publish");
            stream.drop_recipients(&envelope);
        }
    }
}

async fn delta_envelope(run: &Run, data: serde_json::Value) -> laravel::Result<StreamEnvelope> {
    // shortcut: two queries per event to address it; cache the recipients per `Channel` if this shows in a profile.
    let channel = Channel::find_or_fail(run.channel_id).await?;

    Ok(StreamEnvelope {
        workspace_id: channel.workspace_id,
        kind: "run.delta".to_owned(),
        data,
        user_ids: recipient_user_ids(channel.id).await?,
        open_channel_id: Some(channel.id),
    })
}

/// Records the `hello` and reconciles the `Run`s of the `Device`. Returns the `Run`s the daemon reports that the server
/// does not run, which get `run.stop`. `None` when the `Device` is `Revoked`.
async fn admit(device_id: i64, hello: Hello, hello_at: Timestamp) -> laravel::Result<Option<(DeviceRef, Vec<i64>)>> {
    db::transaction(async |_| {
        let mut device = lock(device_id).await?;
        if device.state == DeviceState::Revoked {
            return Ok(None);
        }
        update!(device {
            roots: Json(hello.roots.clone()),
            inventory: Json(hello.inventory.clone()),
            daemon_version: hello.daemon_version.clone(),
            protocol_minor: i32::from(hello.protocol.minor),
            outdated: false,
            state: DeviceState::Online,
            last_connected_at: laravel::now(),
            offline_since: None::<Timestamp>,
        })
        .await?;
        publish(&device).await?;
        let not_running = reconcile(&device, &hello.runs, hello_at).await?;

        Ok(Some((
            DeviceRef {
                id: device.id,
                name: device.name,
            },
            not_running,
        )))
    })
    .await
}

async fn record_inventory(device_id: i64, inventory: &Inventory) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut device = lock(device_id).await?;
        update!(device {
            inventory: Json(inventory.clone()),
        })
        .await?;

        Ok(())
    })
    .await
}

async fn mark_outdated(device_id: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut device = lock(device_id).await?;
        if device.state == DeviceState::Revoked {
            return Ok(());
        }
        update!(device { outdated: true }).await?;

        publish(&device).await
    })
    .await
}

/// A connection that the hub already replaced changes nothing: the newer one owns the state of the `Device`.
async fn disconnected(hub: &DeviceHub, device_id: i64, connection_id: u64) -> laravel::Result<()> {
    if !hub.remove(device_id, connection_id) {
        return Ok(());
    }

    let went_offline = db::transaction(async |_| {
        let mut device = lock(device_id).await?;
        if device.state != DeviceState::Online || hub.connected_device_ids().contains(&device_id) {
            return Ok(false);
        }
        update!(device {
            state: DeviceState::Offline,
            offline_since: laravel::now(),
        })
        .await?;
        publish(&device).await?;

        Ok(true)
    })
    .await?;

    if went_offline {
        dispatch(device_id).await?;
    }

    Ok(())
}

async fn lock(device_id: i64) -> laravel::Result<Device> {
    Device::query()
        .filter(Device::id.eq(device_id))
        .lock_for_update()
        .first_or_fail()
        .await
}

/// Inside a transaction, the event waits for the commit.
async fn publish(device: &Device) -> laravel::Result<()> {
    let updated = DeviceUpdated {
        device_id: device.id,
        state: device.state,
        outdated: device.outdated,
        recipients: device_recipients(device, &active_workspace_ids(device.id).await?).await?,
    };

    updated.dispatch().await
}
