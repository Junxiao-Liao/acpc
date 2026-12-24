"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
exports.createRemoteWindow = createRemoteWindow;
const node_crypto_1 = require("node:crypto");
const electron_1 = require("electron");
const cloud_cache_sync_1 = require("./cloud_cache_sync");
function createRemoteWindow(origin) {
    const remoteSession = electron_1.session.fromPartition(`acpc-remote-${(0, node_crypto_1.randomUUID)()}`, { cache: false });
    remoteSession.setPermissionCheckHandler(() => false);
    remoteSession.setPermissionRequestHandler((_contents, _permission, reply) => reply(false));
    remoteSession.on('will-download', (event) => event.preventDefault());
    const cache = (0, cloud_cache_sync_1.createCloudCache)(remoteSession, origin);
    const window = new electron_1.BrowserWindow({
        width: 1200,
        height: 820,
        show: false,
        autoHideMenuBar: true,
        webPreferences: {
            session: remoteSession,
            sandbox: true,
            contextIsolation: true,
            nodeIntegration: false,
            webSecurity: true,
            webviewTag: false,
        },
    });
    const contents = window.webContents;
    const guard = (event) => {
        let target = null;
        try {
            target = new URL(event.url);
        }
        catch { }
        if (target?.protocol !== 'https:' ||
            target.origin !== origin ||
            target.username !== '' ||
            target.password !== '')
            event.preventDefault();
    };
    contents.setWindowOpenHandler(() => ({ action: 'deny' }));
    contents.on('will-navigate', (event) => guard(event));
    contents.on('will-redirect', (event) => {
        const navigation = event;
        if (navigation.isMainFrame === true)
            guard(navigation);
    });
    contents.on('will-attach-webview', (event) => event.preventDefault());
    window.once('closed', () => {
        cache.invalidate();
        void remoteSession.clearStorageData().catch(() => { });
    });
    return window;
}
