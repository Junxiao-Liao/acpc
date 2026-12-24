"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
exports.openLocalBridge = openLocalBridge;
const local_bridge_commands_1 = require("./local_bridge_commands");
const remote_origin_1 = require("./remote_origin");
const strings_1 = require("./strings");
const NodeWebSocket = WebSocket;
function parseSocketMessage(rawData) {
    try {
        const parsed = JSON.parse(String(rawData));
        return parsed !== null && typeof parsed === 'object'
            ? parsed
            : null;
    }
    catch {
        return null;
    }
}
function isBridgeSuccess(status) {
    return status >= 200 && status < 300;
}
function openLocalBridge({ sidecar, sessionId, title, harness, cwd, hostOrigin, token, onClose, }) {
    const origin = (0, remote_origin_1.remoteOrigin)(hostOrigin);
    if (origin === null)
        throw new Error(strings_1.STRINGS.bridge.hostMustBeHttps);
    if (typeof token !== 'string' || token.trim().length < 8)
        throw new Error(strings_1.STRINGS.bridge.bearerTokenRequired);
    const wsUrl = `${origin.replace(/^https:/, 'wss:')}/api/remote-works/connect`;
    const bridgeTitle = typeof title === 'string' ? title : '';
    const bridgeHarness = typeof harness === 'string' ? harness : '';
    const bridgeCwd = typeof cwd === 'string' ? cwd : '';
    let closed = false;
    let cursor = 0;
    let streamStop = null;
    let streamRetryTimer = null;
    let reconnectTimer = null;
    let heartbeatTimer = null;
    let ws = null;
    let reconnectAttempts = 0;
    let socketGeneration = 0;
    const sendJson = (payload) => {
        const socket = ws;
        if (closed || socket === null || socket.readyState !== NodeWebSocket.OPEN)
            return;
        if (socket.bufferedAmount > 4 * 1024 * 1024) {
            try {
                socket.close();
            }
            catch { }
            return;
        }
        socket.send(JSON.stringify(payload));
    };
    const publishControls = async () => {
        const controls = await (0, local_bridge_commands_1.fetchBridgeControls)(sidecar, sessionId);
        if (controls !== null)
            sendJson({ type: 'controls', controls });
    };
    const stopStream = () => {
        if (streamStop !== null) {
            const stop = streamStop;
            streamStop = null;
            stop();
        }
    };
    const scheduleStreamRetry = () => {
        if (closed || streamRetryTimer !== null)
            return;
        streamRetryTimer = setTimeout(() => {
            streamRetryTimer = null;
            startStream();
        }, 1000);
    };
    const handleStreamEvent = (generation, value) => {
        if (closed || generation !== socketGeneration || value === null || typeof value !== 'object')
            return;
        const event = value;
        if (event.logical_session_id !== sessionId ||
            typeof event.seq !== 'number' ||
            event.seq <= cursor)
            return;
        if (event.seq !== cursor + 1) {
            stopStream();
            scheduleStreamRetry();
            return;
        }
        cursor = event.seq;
        sendJson({ type: 'event', event: value });
    };
    const startStream = () => {
        if (closed || ws === null || ws.readyState !== NodeWebSocket.OPEN || streamStop !== null)
            return;
        const generation = socketGeneration;
        const stop = sidecar.streamEvents(sessionId, cursor, (value) => handleStreamEvent(generation, value), () => {
            if (streamStop !== stop)
                return;
            streamStop = null;
            if (closed || generation !== socketGeneration)
                return;
            scheduleStreamRetry();
        });
        streamStop = stop;
    };
    const clearHeartbeat = () => {
        if (heartbeatTimer !== null) {
            clearInterval(heartbeatTimer);
            heartbeatTimer = null;
        }
    };
    const scheduleReconnect = () => {
        if (closed || reconnectTimer !== null)
            return;
        const base = Math.min(15_000, 500 * 2 ** reconnectAttempts);
        const jitter = Math.floor(Math.random() * (Math.min(1000, Math.floor(base / 2)) + 1));
        reconnectAttempts += 1;
        reconnectTimer = setTimeout(() => {
            reconnectTimer = null;
            connect();
        }, base + jitter);
    };
    const dropSocket = (socket) => {
        if (closed || ws !== socket)
            return;
        ws = null;
        socketGeneration += 1;
        stopStream();
        clearHeartbeat();
        try {
            socket.close();
        }
        catch { }
        scheduleReconnect();
    };
    const handleRegistered = (message) => {
        if (message.work_id !== sessionId)
            return;
        reconnectAttempts = 0;
        cursor =
            typeof message.resume_seq === 'number' &&
                Number.isInteger(message.resume_seq) &&
                message.resume_seq >= 0
                ? message.resume_seq
                : 0;
        stopStream();
        if (heartbeatTimer === null) {
            heartbeatTimer = setInterval(() => {
                sendJson({ type: 'heartbeat' });
            }, 20_000);
        }
        startStream();
    };
    const handleCommand = (message) => {
        void (async () => {
            const requestId = message.request_id;
            try {
                const reply = await (0, local_bridge_commands_1.executeBridgeCommand)(sidecar, sessionId, message);
                if (reply === null)
                    return;
                const ok = isBridgeSuccess(reply.status);
                if (ok &&
                    typeof message.type === 'string' &&
                    local_bridge_commands_1.CONTROLS_REFRESHING_COMMANDS.has(message.type)) {
                    await publishControls();
                }
                sendJson({ type: 'response', request_id: requestId, ok, payload: reply.data ?? {} });
            }
            catch {
                sendJson({
                    type: 'response',
                    request_id: requestId,
                    ok: false,
                    payload: { error: strings_1.STRINGS.bridge.requestFailed },
                });
            }
        })();
    };
    const handleSocketOpen = (socket, generation) => {
        void (async () => {
            const controls = (await (0, local_bridge_commands_1.fetchBridgeControls)(sidecar, sessionId)) ?? {
                models: [],
                commands: [],
            };
            if (closed || ws !== socket || generation !== socketGeneration)
                return;
            sendJson({
                type: 'register',
                id: sessionId,
                title: bridgeTitle || strings_1.STRINGS.bridge.fallbackTitle(bridgeHarness),
                harness: bridgeHarness || 'local',
                cwd: bridgeCwd || '.',
                controls,
                capabilities: ['set_mode', 'tiered_controls', 'file_search'],
            });
        })();
    };
    const handleSocketMessage = (socket, rawData) => {
        const message = parseSocketMessage(rawData);
        if (message === null)
            return;
        if (message.type === 'registered') {
            if (ws === socket)
                handleRegistered(message);
            return;
        }
        if (message.request_id)
            handleCommand(message);
    };
    const connect = () => {
        if (closed || ws !== null)
            return;
        let socket;
        try {
            socket = new NodeWebSocket(wsUrl, {
                headers: { Authorization: `Bearer ${token.trim()}` },
            });
        }
        catch {
            scheduleReconnect();
            return;
        }
        ws = socket;
        socketGeneration += 1;
        const generation = socketGeneration;
        socket.addEventListener('open', () => handleSocketOpen(socket, generation));
        socket.addEventListener('message', (event) => handleSocketMessage(socket, event.data));
        socket.addEventListener('close', () => dropSocket(socket));
        socket.addEventListener('error', () => dropSocket(socket));
    };
    const close = () => {
        if (closed)
            return;
        closed = true;
        if (typeof onClose === 'function')
            onClose();
        stopStream();
        if (streamRetryTimer !== null) {
            clearTimeout(streamRetryTimer);
            streamRetryTimer = null;
        }
        if (reconnectTimer !== null) {
            clearTimeout(reconnectTimer);
            reconnectTimer = null;
        }
        clearHeartbeat();
        const socket = ws;
        ws = null;
        socketGeneration += 1;
        if (socket !== null) {
            try {
                socket.close();
            }
            catch { }
        }
    };
    connect();
    return { close };
}
