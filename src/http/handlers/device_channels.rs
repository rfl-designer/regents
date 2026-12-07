use laravel::axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use laravel::axum::response::Response;
use laravel::task;
use regents_protocol::channel::DaemonMessage;
use tokio::sync::{mpsc, oneshot};

use crate::actions::device_channel::{DaemonLink, Presence, serve};
use crate::http::current_device::CurrentDevice;
use crate::models::Device;

/// The WebSocket of the daemon. `CurrentDevice` comes first, so a bad token gets its 401 before the upgrade check.
pub async fn show(CurrentDevice(device): CurrentDevice, upgrade: WebSocketUpgrade) -> Response {
    // The `on_upgrade` callback runs without the context of the app, so a task that carries the context
    // takes the socket from it. `task::background` would hold the server shutdown until its deadline.
    let (socket_sender, socket_receiver) = oneshot::channel();
    task::spawn(async move {
        if let Ok(socket) = socket_receiver.await {
            relay(device, socket).await;
        }
    });

    upgrade.on_upgrade(async move |socket| {
        let _ = socket_sender.send(socket);
    })
}

async fn relay(device: Device, mut socket: WebSocket) {
    let (incoming_sender, incoming) = mpsc::channel(64);
    let (outgoing, mut outgoing_receiver) = mpsc::channel(256);
    let device_id = device.id;
    let serving = task::spawn(serve(device, DaemonLink { incoming, outgoing }, Presence::default()));

    loop {
        tokio::select! {
            frame = socket.recv() => match frame {
                Some(Ok(Message::Text(text))) => match decode(text.as_str(), device_id) {
                    Decoded::Message(message) => {
                        if incoming_sender.send(*message).await.is_err() {
                            break;
                        }
                    }
                    Decoded::Ignore => {}
                    Decoded::Close => break,
                },
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            message = outgoing_receiver.recv() => match message {
                Some(message) => {
                    let text = serde_json::to_string(&message).expect("a server message serializes");
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                None => break,
            },
        }
    }

    drop(incoming_sender);
    drop(outgoing_receiver);
    let _ = socket.send(Message::Close(None)).await;
    if let Ok(Err(error)) = serving.await {
        tracing::error!(device_id, %error, "the device channel ended with an error");
    }
}

enum Decoded {
    Message(Box<DaemonMessage>),
    Ignore,
    Close,
}

fn decode(text: &str, device_id: i64) -> Decoded {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        tracing::warn!(device_id, "the daemon sent a frame that is not JSON");
        return Decoded::Close;
    };

    match serde_json::from_value(json) {
        Ok(message) => Decoded::Message(Box::new(message)),
        Err(error) => {
            tracing::warn!(device_id, %error, "the daemon sent a message the server does not understand");
            Decoded::Ignore
        }
    }
}
