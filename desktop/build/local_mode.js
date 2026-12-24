"use strict";
var __importDefault = (this && this.__importDefault) || function (mod) {
    return (mod && mod.__esModule) ? mod : { "default": mod };
};
Object.defineProperty(exports, "__esModule", { value: true });
exports.installLocalMode = installLocalMode;
const node_crypto_1 = require("node:crypto");
const node_path_1 = __importDefault(require("node:path"));
const electron_1 = require("electron");
const local_assets_1 = require("./local_assets");
const local_bridge_1 = require("./local_bridge");
const local_requests_1 = require("./local_requests");
const local_sidecar_1 = require("./local_sidecar");
const strings_1 = require("./strings");
function record(value) {
    return typeof value === 'object' && value !== null ? value : null;
}
function configureLocalSession(localSession) {
    const releaseAssets = (0, local_assets_1.serveLocalAssets)(localSession);
    localSession.setPermissionCheckHandler(() => false);
    localSession.setPermissionRequestHandler((_contents, _permission, reply) => reply(false));
    localSession.on('will-download', (event) => event.preventDefault());
    return releaseAssets;
}
function createLocalWindow(localSession) {
    const window = new electron_1.BrowserWindow({
        width: 1200,
        height: 820,
        show: false,
        autoHideMenuBar: true,
        webPreferences: {
            session: localSession,
            preload: node_path_1.default.join(__dirname, 'local_preload.js'),
            sandbox: true,
            contextIsolation: true,
            nodeIntegration: false,
            webSecurity: true,
            webviewTag: false,
        },
    });
    window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
    window.webContents.on('will-navigate', (event) => event.preventDefault());
    window.webContents.on('will-redirect', (event) => event.preventDefault());
    window.webContents.on('will-attach-webview', (event) => event.preventDefault());
    return window;
}
function resolveBridgeTitle(harness, sessionId) {
    const label = typeof harness === 'string' && harness !== '' ? harness : sessionId.slice(0, 8);
    return strings_1.STRINGS.localMode.bridgeTitle(label);
}
function installLocalMode(launcherForEvent) {
    const selected = {
        data: null,
        workspace: electron_1.app.getPath('home'),
    };
    const bridges = new Map();
    const streams = new Map();
    let closing = false;
    let startup = null;
    let pending = null;
    let local = null;
    function isLocalWindowEvent(event) {
        const entry = local;
        if (entry === null || closing || entry.window.isDestroyed() || entry.stopping !== null)
            return false;
        return (event.sender === entry.window.webContents &&
            event.senderFrame !== null &&
            event.senderFrame === entry.window.webContents.mainFrame &&
            event.senderFrame.url === local_assets_1.PAGE);
    }
    function closeAllBridges() {
        for (const bridge of bridges.values())
            bridge.close();
        bridges.clear();
        for (const stop of streams.values())
            stop();
        streams.clear();
    }
    electron_1.ipcMain.handle('choose-local-path', async (event, key) => {
        const owner = launcherForEvent(event);
        const selectedKey = key === 'data' ? 'data' : key === 'workspace' ? 'workspace' : null;
        if (owner === null || selectedKey === null)
            return null;
        const result = await electron_1.dialog.showOpenDialog(owner, {
            title: strings_1.STRINGS.localMode.chooserTitles[selectedKey],
            properties: ['openDirectory'],
        });
        if (result.canceled || launcherForEvent(event) === null)
            return null;
        selected[selectedKey] = result.filePaths[0];
        return selected[selectedKey];
    });
    async function open(paths, signal) {
        let sidecar;
        try {
            sidecar = await (0, local_sidecar_1.launchSidecar)(paths, signal);
        }
        catch {
            return strings_1.STRINGS.localMode.openFailed;
        }
        let window = null;
        let releaseAssets = null;
        const cleanupAssets = () => {
            if (releaseAssets !== null) {
                releaseAssets();
                releaseAssets = null;
            }
        };
        try {
            if (signal.aborted)
                throw new Error(strings_1.STRINGS.localMode.startupAborted);
            const localSession = electron_1.session.fromPartition(`acpc-local-${(0, node_crypto_1.randomUUID)()}`, { cache: false });
            releaseAssets = configureLocalSession(localSession);
            window = createLocalWindow(localSession);
            const entry = { window, sidecar, workspace: paths.workspace, stopping: null };
            local = entry;
            window.once('closed', () => {
                closeAllBridges();
                cleanupAssets();
                entry.stopping = sidecar.close();
                void entry.stopping.then(() => {
                    if (local === entry)
                        local = null;
                }, () => {
                    if (local === entry)
                        local = null;
                });
            });
            await window.loadURL(local_assets_1.PAGE);
            if (signal.aborted || closing || window.isDestroyed())
                throw new Error(strings_1.STRINGS.localMode.startupAborted);
            window.show();
            return null;
        }
        catch {
            if (window !== null && !window.isDestroyed())
                window.destroy();
            cleanupAssets();
            await sidecar.close();
            return strings_1.STRINGS.localMode.openFailed;
        }
    }
    electron_1.ipcMain.handle('open-local-acpc', async (event) => {
        if (launcherForEvent(event) === null)
            return strings_1.STRINGS.localMode.windowCannotOpen;
        if (closing || pending !== null || local !== null)
            return strings_1.STRINGS.localMode.alreadyOpen;
        if (selected.workspace === '')
            return strings_1.STRINGS.localMode.chooseWorkspaceFirst;
        const paths = { data: selected.data, workspace: selected.workspace };
        const controller = new AbortController();
        startup = controller;
        pending = open(paths, controller.signal).finally(() => {
            pending = null;
            startup = null;
        });
        return pending;
    });
    electron_1.ipcMain.handle('local-acpc-request', async (event, action, args) => {
        if (!isLocalWindowEvent(event))
            return { status: 403, data: null, error: strings_1.STRINGS.localMode.forbidden };
        const entry = local;
        if (entry === null)
            return { status: 403, data: null, error: strings_1.STRINGS.localMode.forbidden };
        const built = (0, local_requests_1.localRequest)(action, args);
        if (built === null)
            return { status: 400, data: null, error: strings_1.STRINGS.localMode.invalidRequest };
        try {
            return await entry.sidecar.request(built[0], built[1], built[2], built[3]);
        }
        catch (error) {
            const detail = error instanceof Error ? error.message : strings_1.STRINGS.localMode.localHostUnreachable;
            return { status: 503, data: null, error: detail };
        }
    });
    electron_1.ipcMain.handle('local-acpc-stream-open', async (event, sessionId, afterSeq) => {
        if (!isLocalWindowEvent(event))
            return null;
        if (typeof sessionId !== 'string' ||
            typeof afterSeq !== 'number' ||
            !Number.isSafeInteger(afterSeq) ||
            afterSeq < 0)
            return null;
        const entry = local;
        if (entry === null)
            return null;
        const streamId = (0, node_crypto_1.randomUUID)();
        const stop = entry.sidecar.streamEvents(sessionId, afterSeq, (payload) => {
            if (!entry.window.isDestroyed()) {
                entry.window.webContents.send('local-acpc-stream-event', {
                    streamId,
                    sessionId,
                    event: payload,
                });
            }
        }, (status) => {
            streams.delete(streamId);
            if (!entry.window.isDestroyed()) {
                entry.window.webContents.send('local-acpc-stream-end', { streamId, sessionId, status });
            }
        });
        streams.set(streamId, stop);
        return streamId;
    });
    electron_1.ipcMain.handle('local-acpc-stream-close', async (event, streamId) => {
        if (!isLocalWindowEvent(event) || typeof streamId !== 'string')
            return false;
        const stop = streams.get(streamId);
        if (stop !== undefined) {
            streams.delete(streamId);
            stop();
            return true;
        }
        return false;
    });
    electron_1.ipcMain.handle('local-acpc-notify', async (event, title, body) => {
        if (!isLocalWindowEvent(event))
            return false;
        if (typeof title !== 'string' || typeof body !== 'string')
            return false;
        try {
            if (electron_1.Notification.isSupported()) {
                new electron_1.Notification({ title: title.slice(0, 120), body: body.slice(0, 240) }).show();
                return true;
            }
        }
        catch { }
        return false;
    });
    function disconnectBridge(sessionId) {
        const existing = bridges.get(sessionId);
        if (existing === undefined)
            return false;
        existing.close();
        bridges.delete(sessionId);
        return true;
    }
    electron_1.ipcMain.handle('local-acpc-bridge-connect', async (event, value) => {
        if (!isLocalWindowEvent(event))
            return { ok: false, error: strings_1.STRINGS.localMode.forbidden };
        const payload = record(value);
        if (payload === null)
            return { ok: false, error: strings_1.STRINGS.localMode.invalidBridgeRequest };
        const { sessionId, harness, hostOrigin, token } = payload;
        if (typeof sessionId !== 'string')
            return { ok: false, error: strings_1.STRINGS.localMode.invalidSession };
        disconnectBridge(sessionId);
        const entry = local;
        if (entry === null)
            return { ok: false, error: strings_1.STRINGS.localMode.forbidden };
        try {
            const bridge = (0, local_bridge_1.openLocalBridge)({
                sidecar: entry.sidecar,
                sessionId,
                title: resolveBridgeTitle(harness, sessionId),
                harness,
                cwd: entry.workspace,
                hostOrigin,
                token,
                onClose: () => {
                    if (bridges.get(sessionId) === bridge)
                        bridges.delete(sessionId);
                },
            });
            bridges.set(sessionId, bridge);
            return { ok: true, error: null };
        }
        catch (error) {
            const detail = error instanceof Error ? error.message : strings_1.STRINGS.localMode.openRemoteBridgeFailed;
            return { ok: false, error: detail };
        }
    });
    electron_1.ipcMain.handle('local-acpc-bridge-status', async (event, sessionId) => {
        if (!isLocalWindowEvent(event) || typeof sessionId !== 'string')
            return false;
        return bridges.has(sessionId);
    });
    electron_1.ipcMain.handle('local-acpc-bridge-disconnect', async (event, sessionId) => {
        if (!isLocalWindowEvent(event) || typeof sessionId !== 'string')
            return false;
        return disconnectBridge(sessionId);
    });
    async function close() {
        closing = true;
        closeAllBridges();
        if (startup !== null)
            startup.abort();
        if (pending !== null)
            await pending.catch(() => { });
        const entry = local;
        if (entry !== null) {
            if (!entry.window.isDestroyed())
                entry.window.destroy();
            const stopping = entry.stopping ?? entry.sidecar.close();
            await stopping.catch(() => { });
        }
    }
    return { close };
}
