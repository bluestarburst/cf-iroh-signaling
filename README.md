# Iroh Cloudflare Signaling with Durable Objects

This project provides a **real-time signaling server** for Iroh using **Cloudflare Durable Objects** and **WebSockets**.

It allows peers to discover each other instantly by connecting to a central "room" within a Durable Object. When a node announces itself, the server broadcasts its ticket to all other connected peers, creating a fully connected mesh network.

## Architecture

1.  **Durable Object (`SignalingHub`)**: maintained state of active WebSocket connections.
2.  **WebSockets**: persistent connections for low-latency signaling.
3.  **Authentication**: `x-p2p-secret` header required for connection.

## Prerequisites

-   [Node.js](https://nodejs.org/) & npm
-   [Wrangler](https://developers.cloudflare.com/workers/wrangler/install-and-update/) (`npm install -g wrangler`)
-   A Cloudflare account (Paid plan required for Durable Objects, or Workers Unbound if available on Free? *Note: Durable Objects usually require a paid Workers plan*).

## Quick Start

1.  **Run the Setup Script**:
    The setup script initializes the project, handles authentication, generates a secret, and deploys the worker.

    **Basic Usage:**
    ```bash
    ./setup.sh
    ```
    This creates an app named `iroh-signal-worker`.

    **Custom App Name:**
    ```bash
    ./setup.sh my-mesh-network
    ```

2.  **Environment Setup**:
    The script automatically generates a `.env` file in the root directory:
    ```bash
    CF_WORKER_URL="https://my-mesh-network.<YOUR_SUBDOMAIN>.workers.dev"
    P2P_SECRET="<GENERATED_SECRET>"
    ```

3.  **Run Clients**:
    Run your Rust clients. They will automatically load usage from `.env` and connect to the signaling server.
    ```bash
    cargo run
    ```
    A random Peer ID is generated on startup. Run multiple instances to see them discover each other!

## Troubleshooting

-   **Deployment Fails**: Ensure you are logged in (`wrangler login`) and have Durable Objects available on your account.
-   **Wrong URL**: Verify your subdomain in the `.env` file matches your Cloudflare Worker URL.
