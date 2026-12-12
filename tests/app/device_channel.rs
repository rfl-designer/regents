use crate::support;

use std::time::Duration;

use app::actions::device_channel::Presence;
use app::actions::devices::revoke_device;
use app::events::DeviceUpdated;
use app::models::{Device, DeviceState};
use laravel::event;
use laravel::testing::prelude::*;
use regents_protocol::PROTOCOL_VERSION;
use regents_protocol::channel::{DaemonMessage, DeviceRef, ServerMessage};
use regents_protocol::inventory::{CliInventory, Inventory};
use support::fake_daemon::FakeDaemon;

fn quick(ping_every: u64, pong_timeout: u64) -> Presence {
    Presence {
        ping_every: Duration::from_millis(ping_every),
        pong_timeout: Duration::from_millis(pong_timeout),
        hello_timeout: Duration::from_millis(1000),
    }
}

async fn reload(device: &Device) -> laravel::Result<Device> {
    Device::find_or_fail(device.id).await
}

async fn online_daemon(device: &Device, presence: Presence) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(device, presence);
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await;

    daemon
}

#[laravel::test]
async fn an_incompatible_hello_gets_incompatible_and_marks_the_device_outdated(
    _app: Application,
) -> laravel::Result<()> {
    let events = event::fake();
    let device = Device::factory().create().await?;
    let mut daemon = FakeDaemon::connect(&device, Presence::default());

    daemon.send(FakeDaemon::hello_with_protocol("1.0")).await;

    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Incompatible {
            expected: PROTOCOL_VERSION
        })
    );
    assert!(daemon.closed().await);
    let device = reload(&device).await?;
    assert_eq!(device.state, DeviceState::Offline);
    assert!(device.outdated);
    assert!(device.roots.0.is_empty());
    events.assert_dispatched_where::<DeviceUpdated>(|event| {
        event.device_id == device.id && event.state == DeviceState::Offline && event.outdated
    });

    Ok(())
}

#[laravel::test]
async fn a_hello_of_protocol_2_0_connects_without_incompatible(_app: Application) -> laravel::Result<()> {
    let device = Device::factory().create().await?;
    let mut daemon = FakeDaemon::connect(&device, Presence::default());

    daemon.send(FakeDaemon::hello_with_protocol("2.0")).await;

    assert!(matches!(daemon.recv().await, Some(ServerMessage::Welcome { .. })));
    let device = reload(&device).await?;
    assert_eq!(device.state, DeviceState::Online);
    assert!(!device.outdated);

    Ok(())
}

#[laravel::test]
async fn the_hello_records_the_protocol_minor(_app: Application) -> laravel::Result<()> {
    for (hello, minor, knows) in [
        (FakeDaemon::hello_with_protocol("2.6"), 6, true),
        (FakeDaemon::hello_with_protocol("2.5"), 5, false),
        (FakeDaemon::default_hello(), 2, false),
    ] {
        let device = Device::factory().create().await?;
        let mut daemon = FakeDaemon::connect(&device, Presence::default());

        daemon.send(hello).await;

        assert!(matches!(daemon.recv().await, Some(ServerMessage::Welcome { .. })));
        let device = reload(&device).await?;
        assert_eq!((device.protocol_minor, device.knows_task_worktrees()), (minor, knows));
    }

    Ok(())
}

#[laravel::test]
async fn a_valid_hello_records_roots_and_inventory_and_marks_the_device_online(
    _app: Application,
) -> laravel::Result<()> {
    let events = event::fake();
    let device = Device::factory().create().await?;
    let mut daemon = FakeDaemon::connect(&device, Presence::default());

    daemon.send(FakeDaemon::default_hello()).await;

    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Welcome {
            device: DeviceRef {
                id: device.id,
                name: device.name.clone()
            },
            runs: vec![],
        })
    );
    let device = reload(&device).await?;
    assert_eq!(device.state, DeviceState::Online);
    assert!(!device.outdated);
    assert_eq!(device.roots.0, ["/srv"]);
    assert_eq!(device.daemon_version.as_deref(), Some("0.1.0"));
    assert_eq!(
        device.inventory.map(|inventory| inventory.0),
        Some(Inventory {
            mcp_servers: vec![],
            claude: CliInventory {
                installed: true,
                version: Some("2.0.1".to_owned()),
                logged_in: true
            },
            codex: CliInventory {
                installed: true,
                version: Some("0.172.0".to_owned()),
                logged_in: true
            },
            agy: CliInventory::default(),
        })
    );
    assert!(device.last_connected_at.is_some());
    assert!(device.offline_since.is_none());
    events.assert_dispatched_where::<DeviceUpdated>(|event| {
        event.device_id == device.id && event.state == DeviceState::Online && !event.outdated
    });

    Ok(())
}

#[laravel::test]
async fn a_hello_clears_the_outdated_mark_and_the_offline_time(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let mut device = Device::factory().create().await?;
    laravel::model::update!(device {
        outdated: true,
        offline_since: laravel::now()
    })
    .await?;

    let _daemon = online_daemon(&device, Presence::default()).await;

    let device = reload(&device).await?;
    assert!(!device.outdated);
    assert!(device.offline_since.is_none());

    Ok(())
}

#[laravel::test]
async fn a_message_before_the_hello_closes_the_connection(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let device = Device::factory().create().await?;
    let mut daemon = FakeDaemon::connect(&device, Presence::default());

    daemon.send(DaemonMessage::Pong).await;

    assert!(daemon.closed().await);
    assert_eq!(reload(&device).await?.state, DeviceState::Offline);

    Ok(())
}

#[laravel::test]
async fn a_late_hello_closes_the_connection(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let device = Device::factory().create().await?;
    let presence = Presence {
        hello_timeout: Duration::from_millis(50),
        ..Presence::default()
    };
    let mut daemon = FakeDaemon::connect(&device, presence);

    assert!(daemon.closed().await);
    assert_eq!(reload(&device).await?.state, DeviceState::Offline);

    Ok(())
}

#[laravel::test]
async fn a_daemon_that_stops_answering_pings_goes_offline_and_a_late_pong_does_not_revive_it(
    _app: Application,
) -> laravel::Result<()> {
    let _events = event::fake();
    let device = Device::factory().create().await?;
    let mut daemon = FakeDaemon::connect(&device, quick(20, 60));
    daemon.answer_pings(false);
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await;

    assert!(daemon.closed().await);

    let offline = reload(&device).await?;
    assert_eq!(offline.state, DeviceState::Offline);
    assert!(offline.offline_since.is_some());
    daemon.send_ignoring_closed(DaemonMessage::Pong).await;
    assert_eq!(reload(&device).await?.state, DeviceState::Offline);

    Ok(())
}

#[laravel::test]
async fn a_daemon_that_answers_pings_stays_online(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let device = Device::factory().create().await?;
    let mut daemon = online_daemon(&device, quick(20, 60)).await;

    assert_eq!(daemon.recv().await, None, "only pings arrive, and `recv` answers them");

    assert_eq!(reload(&device).await?.state, DeviceState::Online);

    Ok(())
}

#[laravel::test]
async fn a_closed_connection_leaves_the_device_offline(_app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let device = Device::factory().create().await?;
    let mut daemon = online_daemon(&device, Presence::default()).await;

    daemon.disconnect();

    assert!(daemon.closed().await);
    let device = reload(&device).await?;
    assert_eq!(device.state, DeviceState::Offline);
    assert!(device.offline_since.is_some());
    events.assert_dispatched_where::<DeviceUpdated>(|event| {
        event.device_id == device.id && event.state == DeviceState::Offline
    });

    Ok(())
}

#[laravel::test]
async fn the_presence_tick_takes_an_online_device_without_connection_offline(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let orphan = Device::factory().online().create().await?;
    let connected = Device::factory().create().await?;
    let _daemon = online_daemon(&connected, Presence::default()).await;

    app.tick("device-presence").await?;
    app.tick("device-presence").await?;

    let orphan = reload(&orphan).await?;
    assert_eq!(orphan.state, DeviceState::Offline);
    assert!(orphan.offline_since.is_some());
    assert_eq!(reload(&connected).await?.state, DeviceState::Online);
    events.assert_dispatched_times::<DeviceUpdated>(2);

    Ok(())
}

#[laravel::test]
async fn a_console_command_does_not_run_the_presence_tick(app: Application) -> laravel::Result<()> {
    let device = Device::factory().online().create().await?;

    app.command("inspire").await.assert_successful();

    assert_eq!(reload(&device).await?.state, DeviceState::Online);

    Ok(())
}

#[laravel::test]
async fn a_second_connection_ends_the_first_and_the_device_stays_online(app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let device = Device::factory().create().await?;
    let mut first = online_daemon(&device, Presence::default()).await;
    let _second = online_daemon(&device, Presence::default()).await;

    assert!(first.closed().await);

    assert_eq!(reload(&device).await?.state, DeviceState::Online);
    app.tick("device-presence").await?;
    assert_eq!(reload(&device).await?.state, DeviceState::Online);

    Ok(())
}

#[laravel::test]
async fn revoking_the_device_sends_revoked_and_closes_the_connection(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let device = Device::factory().create().await?;
    let mut daemon = online_daemon(&device, Presence::default()).await;

    revoke_device(&device).await?;

    assert_eq!(daemon.recv().await, Some(ServerMessage::Revoked));
    assert!(daemon.closed().await);
    assert_eq!(reload(&device).await?.state, DeviceState::Revoked);

    Ok(())
}

#[laravel::test]
async fn a_revoked_device_that_says_hello_gets_revoked_and_stays_revoked(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let device = Device::factory().revoked().create().await?;
    let mut daemon = FakeDaemon::connect(&device, Presence::default());

    daemon.send(FakeDaemon::default_hello()).await;

    assert_eq!(daemon.recv().await, Some(ServerMessage::Revoked));
    assert!(daemon.closed().await);
    let device = reload(&device).await?;
    assert_eq!(device.state, DeviceState::Revoked);
    assert!(device.roots.0.is_empty());

    Ok(())
}

#[laravel::test]
async fn the_channel_refuses_an_unknown_or_revoked_token(app: Application) -> laravel::Result<()> {
    Device::factory().revoked().with_token("revogado").create().await?;

    app.get("/api/device/channel")
        .header("authorization", "Bearer desconhecido")
        .await
        .assert_status(401);
    app.get("/api/device/channel")
        .header("authorization", "Bearer revogado")
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test]
async fn a_device_that_the_host_cli_revoked_is_disconnected_by_the_server(app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let device = Device::factory().create().await?;
    let other = Device::factory().create().await?;
    let mut daemon = online_daemon(&device, Presence::default()).await;
    let _kept = online_daemon(&other, Presence::default()).await;
    let mut revoked = reload(&device).await?;
    laravel::model::update!(revoked {
        state: DeviceState::Revoked
    })
    .await?;

    app.tick("device-revocations").await?;

    assert_eq!(daemon.recv().await, Some(ServerMessage::Revoked));
    assert!(daemon.closed().await);
    let hub = laravel::resolve::<app::services::device_hub::DeviceHub>().await?;
    assert_eq!(hub.connected_device_ids(), [other.id]);

    Ok(())
}
