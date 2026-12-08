use app::actions::device_channel::{DaemonLink, Presence, serve};
use app::models::Device;
use laravel::task;
use laravel::time::ToSpan;
use regents_protocol::Version;
use regents_protocol::channel::{DaemonMessage, Hello, Platform, ServerMessage};
use regents_protocol::inventory::{CliInventory, Inventory};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// The daemon side of `serve`, over in-memory channels.
pub struct FakeDaemon {
    to_server: mpsc::Sender<DaemonMessage>,
    from_server: mpsc::Receiver<ServerMessage>,
    serving: JoinHandle<laravel::Result<()>>,
    answer_pings: bool,
}

impl FakeDaemon {
    pub fn connect(device: &Device, presence: Presence) -> Self {
        let (to_server, incoming) = mpsc::channel(64);
        let (outgoing, from_server) = mpsc::channel(256);
        let serving = task::spawn(serve(device.clone(), DaemonLink { incoming, outgoing }, presence));

        Self {
            to_server,
            from_server,
            serving,
            answer_pings: true,
        }
    }

    pub fn answer_pings(&mut self, answer: bool) {
        self.answer_pings = answer;
    }

    pub async fn send(&self, message: DaemonMessage) {
        self.to_server.send(message).await.expect("the server still listens");
    }

    /// The next message that is not a `ping`, or `None` when the server closed the connection or 2 s went by.
    pub async fn recv(&mut self) -> Option<ServerMessage> {
        let next = async {
            loop {
                let message = self.from_server.recv().await?;
                if message != ServerMessage::Ping {
                    return Some(message);
                }
                if self.answer_pings {
                    let _ = self.to_server.send(DaemonMessage::Pong).await;
                }
            }
        };

        task::timeout(2.seconds(), next).await.ok()?
    }

    /// `true` when `serve` ended within 2 s, which closes the connection of the daemon.
    pub async fn closed(&mut self) -> bool {
        task::timeout(2.seconds(), &mut self.serving).await.is_ok()
    }

    pub async fn send_ignoring_closed(&self, message: DaemonMessage) {
        let _ = self.to_server.send(message).await;
    }

    /// The daemon hangs up.
    pub fn disconnect(&mut self) {
        let (closed, _) = mpsc::channel(1);
        self.to_server = closed;
    }

    pub fn default_hello() -> DaemonMessage {
        Self::hello_with_protocol("2.2")
    }

    pub fn hello_with_protocol(protocol: &str) -> DaemonMessage {
        DaemonMessage::Hello(Hello {
            protocol: Version::parse(protocol).expect("a valid protocol version"),
            daemon_version: "0.1.0".to_owned(),
            platform: Platform::Macos,
            roots: vec!["/srv".to_owned()],
            inventory: Inventory {
                mcp_servers: vec![],
                claude: CliInventory {
                    installed: true,
                    version: Some("2.0.1".to_owned()),
                    logged_in: true,
                },
                codex: CliInventory {
                    installed: true,
                    version: Some("0.172.0".to_owned()),
                    logged_in: true,
                },
                agy: CliInventory::default(),
            },
            runs: vec![],
            approvals: vec![],
        })
    }
}
