
interface Env {
    SIGNALING: DurableObjectNamespace;
    P2P_SECRET: string;
}

// Durable Object Class
export class SignalingHub implements DurableObject {
    state: DurableObjectState;
    sessions: Map<WebSocket, any>; // Keep track of sessions and their potential metadata (like peerId)
    env: Env;

    constructor(state: DurableObjectState, env: Env) {
        this.state = state;
        this.env = env;
        this.sessions = new Map();

        // Restore any stored state if necessary (not needed for ephemeral signaling usually)
    }

    async fetch(request: Request): Promise<Response> {
        // Upgrade to WebSocket
        if (request.headers.get("Upgrade") !== "websocket") {
            return new Response("Expected WebSocket", { status: 426 });
        }

        const pair = new WebSocketPair();
        const client = pair[0];
        const server = pair[1];

        this.state.acceptWebSocket(server);
        this.sessions.set(server, { tags: [] });

        return new Response(null, { status: 101, webSocket: client });
    }

    async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer) {
        let msgStr: string;
        if (typeof message === "string") {
            msgStr = message;
        } else {
            msgStr = new TextDecoder().decode(message);
        }

        try {
            const data = JSON.parse(msgStr);

            if (data.type === 'announce') {
                // 1. Store this peer's info
                this.sessions.set(ws, { peerId: data.peerId, ticket: data.ticket });

                // 2. Broadcast to everyone else AND send everyone else to this peer
                for (const [otherWs, otherData] of this.sessions) {
                    if (otherWs === ws) continue;

                    // Send new peer to existing peer
                    try {
                        otherWs.send(msgStr);
                    } catch (e) {
                        this.sessions.delete(otherWs);
                    }

                    // Send existing peer to new peer
                    if (otherData && otherData.ticket) {
                        const existingPeerMsg = JSON.stringify({
                            type: 'announce',
                            peerId: otherData.peerId,
                            ticket: otherData.ticket
                        });
                        ws.send(existingPeerMsg);
                    }
                }
            }
        } catch (e) {
            // Ignore malformed JSON
        }
    }

    async webSocketClose(ws: WebSocket, code: number, reason: string, wasClean: boolean) {
        this.sessions.delete(ws);
    }

    async webSocketError(ws: WebSocket, error: any) {
        this.sessions.delete(ws);
    }
}

export default {
    async fetch(request: Request, env: Env): Promise<Response> {
        const url = new URL(request.url);

        // PSK Check
        const authHeader = request.headers.get("x-p2p-secret");
        if (!env.P2P_SECRET) {
            return new Response("Server Misconfigured: P2P_SECRET missing", { status: 500 });
        }
        if (!authHeader || authHeader !== env.P2P_SECRET) {
            // Allow websocket connections meant for the DO to pass if we want strict upgrading there, 
            // but usually auth entrypoint is best.
            // Note: WebSocket clients might pass auth in query param or protocol if headers aren't supported easily by client lib.
            // For now assume headers are okay or we check query.
            return new Response("Unauthorized", { status: 401 });
        }

        // Route everything to a single "default" room for this mesh
        // Or we could use the path to define rooms: /room-1
        const id = env.SIGNALING.idFromName("default-mesh");
        const stub = env.SIGNALING.get(id);

        return stub.fetch(request);
    },
};
