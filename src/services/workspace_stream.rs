use std::sync::{Arc, Mutex};

use laravel::prelude::*;
use laravel::redis::{self, Subscription};
use laravel::stream::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::models::{Locale, Notice};
use crate::support::i18n::tr;

/// One event of the `Workspace` stream, with the `User`s whose tabs receive it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamEnvelope {
    pub workspace_id: i64,
    pub kind: String,
    pub data: serde_json::Value,
    pub user_ids: Vec<i64>,
    /// With a value, only the connections that have this `Channel` open receive the envelope.
    #[serde(default)]
    pub open_channel_id: Option<i64>,
}

impl StreamEnvelope {
    /// The envelope as a reader of `locale` sees it: the text that Regents wrote in a `Message` or in the error of a `Run`.
    /// The stream sends one payload to every tab, so each connection translates its own copy.
    pub fn localize(&mut self, locale: Locale) {
        if locale == Locale::PtBr {
            return;
        }
        match self.kind.as_str() {
            "message.created" => {
                if let Some(notice) = self
                    .data
                    .get("notice")
                    .cloned()
                    .and_then(|notice| serde_json::from_value::<Notice>(notice).ok())
                    && self.data.get("deleted_at").is_none_or(Value::is_null)
                {
                    self.data["body"] = Value::String(notice.text(locale));
                }
                if let Some(run) = self.data.get_mut("run") {
                    translate_error(run, locale);
                }
            }
            "run.updated" => translate_error(&mut self.data, locale),
            _ => {}
        }
    }

    fn addresses(&self, connection: &Connection) -> bool {
        connection.workspace_id == self.workspace_id
            && self.user_ids.contains(&connection.user_id)
            && self
                .open_channel_id
                .is_none_or(|channel_id| connection.open_channel_ids.contains(&channel_id))
    }
}

fn translate_error(run: &mut Value, locale: Locale) {
    if let Some(Value::String(error)) = run.get_mut("error") {
        *error = tr(locale, error).into_owned();
    }
}

/// Fans the envelopes that any server process publishes on Redis out to this process's open
/// streams.
#[derive(Clone)]
pub struct WorkspaceStream {
    channel: String,
    connections: Arc<Mutex<Vec<Connection>>>,
}

struct Connection {
    workspace_id: i64,
    user_id: i64,
    open_channel_ids: Vec<i64>,
    sender: mpsc::Sender<StreamEnvelope>,
}

/// One open stream. Dropping it removes it from the hub.
pub struct StreamConnection {
    pub receiver: mpsc::Receiver<StreamEnvelope>,
    connections: Arc<Mutex<Vec<Connection>>>,
}

impl WorkspaceStream {
    /// The hub, returned once its Redis subscription is listening, so no publish comes before it.
    pub async fn subscribed() -> Self {
        let mut channel = "regents:workspace-stream".to_owned();
        if laravel::config().app.env.as_str() == "testing" {
            // Parallel tests have separate databases with the same ids.
            channel = format!("{channel}:{}", laravel::str::random(12));
        }
        let stream = Self {
            channel,
            connections: Arc::default(),
        };
        let subscription = stream.subscribe().await;
        laravel::task::spawn(stream.clone().listen(subscription));

        stream
    }

    pub fn channel_name(&self) -> &str {
        &self.channel
    }

    pub fn open_connections(&self) -> usize {
        self.connections.lock().unwrap().len()
    }

    pub fn connect(&self, workspace_id: i64, user_id: i64, open_channel_ids: Vec<i64>) -> StreamConnection {
        let (sender, receiver) = mpsc::channel(256);
        self.connections.lock().unwrap().push(Connection {
            workspace_id,
            user_id,
            open_channel_ids,
            sender,
        });

        StreamConnection {
            receiver,
            connections: self.connections.clone(),
        }
    }

    pub fn deliver(&self, envelope: &StreamEnvelope) {
        let closes = envelope.kind == "membership.changed";
        self.connections.lock().unwrap().retain(|connection| {
            // A full buffer closes the stream: the tab reconnects and reloads what it missed.
            !envelope.addresses(connection) || (connection.sender.try_send(envelope.clone()).is_ok() && !closes)
        });
    }

    pub async fn publish(&self, envelope: &StreamEnvelope) -> laravel::Result<()> {
        let published = async { redis::default_connection()?.publish(&self.channel, envelope).await }.await;
        if !matches!(published, Ok(1..)) {
            // This process's subscription is down or reconnecting, so the recipients' tabs here miss the envelope:
            // closing them makes them reconnect and reload it.
            // shortcut: with several processes, any other subscriber counts as delivered and a failed publish closes
            // only this process's tabs; upgrade when the app runs more than one process.
            self.drop_recipients(envelope);
        }

        published.map(|_| ())
    }

    /// Closes the connections of this process that would receive the envelope: they reconnect and reload.
    pub fn drop_recipients(&self, envelope: &StreamEnvelope) {
        self.connections
            .lock()
            .unwrap()
            .retain(|connection| !envelope.addresses(connection));
    }

    async fn subscribe(&self) -> Option<Subscription> {
        let subscription = async { redis::default_connection()?.subscribe(self.channel.as_str()).await };
        match subscription.await {
            Ok(subscription) => Some(subscription),
            Err(error) => {
                tracing::error!(%error, "couldn't subscribe to the Workspace stream");
                None
            }
        }
    }

    async fn listen(self, mut subscription: Option<Subscription>) {
        loop {
            while let Some(message) = match subscription.as_mut() {
                Some(messages) => messages.next().await,
                None => None,
            } {
                match message.json::<StreamEnvelope>() {
                    Ok(envelope) => self.deliver(&envelope),
                    Err(error) => tracing::error!(%error, "skipped an unreadable Workspace stream message"),
                }
            }
            laravel::task::sleep(1.seconds()).await;
            subscription = self.subscribe().await;
            if subscription.is_some() {
                // Closing makes every tab reconnect and reload what was published while this was down. A drop the
                // framework's `Subscription` reconnects by itself never gets here; `publish` covers that one.
                self.connections.lock().unwrap().clear();
            }
        }
    }
}

impl Drop for StreamConnection {
    fn drop(&mut self) {
        self.receiver.close();
        self.connections
            .lock()
            .unwrap()
            .retain(|connection| !connection.sender.is_closed());
    }
}
