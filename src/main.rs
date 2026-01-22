use anyhow::Result;
use dotenv::dotenv;
use iroh::endpoint::Endpoint;
use std::str::FromStr;

mod signaling;
use signaling::CloudflareSignaling;

const ALPN: &[u8] = b"cf-signaling/p2p/1";

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    // Generate Random Host ID
    let my_id = uuid::Uuid::new_v4().to_string();

    // 1. Setup Signaling
    let signaler = CloudflareSignaling::from_env()?;
    println!("Signaling configured via Cloudflare: {}", my_id);

    // 2. Start Iroh
    // 2. Start Iroh (Wait for relay addresses)
    let endpoint = Endpoint::builder()
        .discovery_n0()
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await?;
    println!("Iroh Node ID: {}", endpoint.node_id());

    // Wait for the relay connection to be established to ensure the ticket is reachable
    let mut addr = endpoint.node_addr().await?;
    let start = std::time::Instant::now();
    while addr.direct_addresses().next().is_none() && start.elapsed().as_secs() < 5 {
        // Wait for potential direct addresses (upnp/stun)
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
        addr = endpoint.node_addr().await?;
    }

    // Ensure we have a relay URL at minimum
    if addr.relay_url().is_none() {
        println!("Warning: No relay URL found. Connection might fail behind NAT.");
    }

    println!("Addresses: {:?}", addr);
    let my_ticket = iroh::ticket::NodeTicket::new(addr).to_string();

    // 3. Connect to Signaling Server
    println!("Connecting to signaling server...");
    let mut conn = signaler.connect(&my_id, &my_ticket).await?;
    println!("Connected! Waiting for peers...");

    // Spawn a task to handle incoming connections (The "Listener" side)
    let endpoint_listener = endpoint.clone();
    tokio::spawn(async move {
        while let Some(incoming) = endpoint_listener.accept().await {
            match incoming.await {
                Ok(connection) => {
                    println!("ACCEPTED CONNECTION");
                    // Handle incoming streams
                    let connection = connection;
                    tokio::spawn(async move {
                        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
                            if let Ok(buf) = recv.read_to_end(1024).await {
                                let msg = String::from_utf8_lossy(&buf);
                                println!("RECEIVED MESSAGE: '{}' from {}", msg, "Peer");

                                if msg == "ping" {
                                    println!("Sending 'pong' response...");
                                    let _ = send.write_all(b"pong").await;
                                    let _ = send.finish();
                                }
                            }
                        }
                    });
                }
                Err(e) => eprintln!("Failed to accept connection: {}", e),
            }
        }
    });

    // 4. Listen for peers
    while let Some(msg_res) = conn.next_message().await {
        match msg_res {
            Ok(msg) => {
                // Ignore self
                if msg.peer_id == my_id {
                    continue;
                }

                println!("Received announcement from peer: {}", msg.peer_id);

                // Parse ticket
                match iroh::ticket::NodeTicket::from_str(&msg.ticket) {
                    Ok(peer_ticket) => {
                        println!("Adding peer node: {}", peer_ticket.node_addr().node_id);
                        endpoint.add_node_addr(peer_ticket.node_addr().clone())?;

                        println!("Attempting connection to {}...", msg.peer_id);

                        // Tie-breaking: Only connect if my_id < peer_id
                        if my_id < msg.peer_id {
                            println!("I am the INITIATOR for peer {}", msg.peer_id);

                            let ep = endpoint.clone();
                            let peer_addr = peer_ticket.node_addr().clone();
                            let peer_id_str = msg.peer_id.clone();

                            tokio::spawn(async move {
                                // Retry logic
                                let mut attempts = 0;
                                const MAX_ATTEMPTS: u32 = 3;

                                while attempts < MAX_ATTEMPTS {
                                    attempts += 1;
                                    println!(
                                        "Connection attempt {}/{} to {}",
                                        attempts, MAX_ATTEMPTS, peer_id_str
                                    );

                                    let connect_fut = ep.connect(peer_addr.clone(), ALPN);
                                    match tokio::time::timeout(
                                        std::time::Duration::from_secs(10),
                                        connect_fut,
                                    )
                                    .await
                                    {
                                        Ok(Ok(connection)) => {
                                            println!("CONNECTION ESTABLISHED WITH {}", peer_id_str);
                                            // Send initial ping to establish flow
                                            if let Ok((mut send, mut recv)) =
                                                connection.open_bi().await
                                            {
                                                println!("Sending 'ping' to {}", peer_id_str);
                                                let _ = send.write_all(b"ping").await;
                                                let _ = send.finish();

                                                // Wait for pong
                                                if let Ok(buf) = recv.read_to_end(1024).await {
                                                    let msg = String::from_utf8_lossy(&buf);
                                                    println!(
                                                        "RECEIVED RESPONSE: '{}' from {}",
                                                        msg, peer_id_str
                                                    );
                                                }
                                            }
                                            break;
                                        }
                                        Ok(Err(e)) => {
                                            eprintln!(
                                                "Connection failed to {}: {}",
                                                peer_id_str, e
                                            );
                                        }
                                        Err(_) => {
                                            eprintln!("Connection timed out to {}", peer_id_str);
                                        }
                                    }
                                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                                }
                            });
                        } else {
                            println!(
                                "I am the LISTENER for peer {} (waiting for them to connect)",
                                msg.peer_id
                            );
                        }
                    }
                    Err(e) => eprintln!("Invalid ticket from {}: {}", msg.peer_id, e),
                }
            }
            Err(e) => eprintln!("Signaling error: {}", e),
        }
    }

    println!("Signaling connection closed.");
    Ok(())
}
