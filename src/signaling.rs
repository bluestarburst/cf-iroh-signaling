use anyhow::{anyhow, Context, Result};
use futures_util::{SinkExt, StreamExt};

use serde::{Deserialize, Serialize};
use std::env;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};
use url::Url;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SignalMessage {
    #[serde(rename = "type")]
    pub type_name: String, // "announce"
    #[serde(rename = "peerId")]
    pub peer_id: String,
    pub ticket: String,
}

pub struct CloudflareSignaling {
    worker_url: String,
    secret: String,
}

impl CloudflareSignaling {
    /// Load config strictly from Environment Variables
    pub fn from_env() -> Result<Self> {
        let url = env::var("CF_WORKER_URL").context("Missing env var: CF_WORKER_URL")?;
        let url = url.trim_end_matches('/').to_string();
        let secret = env::var("P2P_SECRET").context("Missing env var: P2P_SECRET")?;

        Ok(Self {
            worker_url: url,
            secret,
        })
    }

    /// Connect to the signaling server, announce presence, and return a stream of peer announcements.
    pub async fn connect(&self, my_id: &str, my_ticket: &str) -> Result<SignalingConnection> {
        let mut url = Url::parse(&self.worker_url)?;

        // Ensure scheme is ws/wss
        if url.scheme() == "http" {
            url.set_scheme("ws")
                .map_err(|_| anyhow!("Invalid scheme"))?;
        } else if url.scheme() == "https" {
            url.set_scheme("wss")
                .map_err(|_| anyhow!("Invalid scheme"))?;
        }

        let host = url
            .host_str()
            .ok_or_else(|| anyhow!("Invalid host in URL"))?;

        let request = http::Request::builder()
            .uri(url.as_str())
            .header("Host", host)
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", generate_key())
            .header("x-p2p-secret", &self.secret)
            .body(())?;

        let (ws_stream, _) = connect_async(request).await?;
        println!("Connected to Signaling Server via WebSocket");

        let (mut write, read) = ws_stream.split();

        // Send initial announcement
        let msg = SignalMessage {
            type_name: "announce".to_string(),
            peer_id: my_id.to_string(),
            ticket: my_ticket.to_string(),
        };
        let json = serde_json::to_string(&msg)?;
        write.send(Message::Text(json)).await?;
        println!("Announced self to network.");

        // Spawn background task to handle writes and Pings
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Message>(10);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    msg = rx.recv() => {
                        match msg {
                            Some(m) => {
                                if let Err(e) = write.send(m).await {
                                    eprintln!("Failed to send message: {}", e);
                                    break;
                                }
                            }
                            None => break, // Channel closed
                        }
                    }
                    _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {
                        // Send Ping to keep connection alive
                        if let Err(e) = write.send(Message::Ping(vec![])).await {
                             eprintln!("Failed to send ping: {}", e);
                             break;
                        }
                    }
                }
            }
        });

        Ok(SignalingConnection { _tx: tx, read })
    }
}

pub struct SignalingConnection {
    _tx: tokio::sync::mpsc::Sender<Message>,
    read: futures_util::stream::SplitStream<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    >,
}

impl SignalingConnection {
    pub async fn next_message(&mut self) -> Option<Result<SignalMessage>> {
        while let Some(msg) = self.read.next().await {
            match msg {
                Ok(Message::Text(text)) => match serde_json::from_str::<SignalMessage>(&text) {
                    Ok(signal) => return Some(Ok(signal)),
                    Err(e) => eprintln!("Failed to parse signal: {} content: {}", e, text),
                },
                Ok(Message::Close(_)) => return None,
                Ok(Message::Ping(_)) => {
                    // Auto-reply to pong is handled by tungstenite, but good to know
                }
                Err(e) => return Some(Err(anyhow!(e))),
                _ => {} // Ignore Pong/Binary
            }
        }
        None
    }
}
