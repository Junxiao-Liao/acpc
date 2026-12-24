"use strict";
var __importDefault = (this && this.__importDefault) || function (mod) {
    return (mod && mod.__esModule) ? mod : { "default": mod };
};
Object.defineProperty(exports, "__esModule", { value: true });
const node_path_1 = __importDefault(require("node:path"));
const node_url_1 = require("node:url");
const electron_1 = require("electron");
const cloud_cache_store_1 = require("./cloud_cache_store");
const local_assets_1 = require("./local_assets");
const local_mode_1 = require("./local_mode");
const remote_origin_1 = require("./remote_origin");
const remote_window_1 = require("./remote_window");
const strings_1 = require("./strings");
(0, local_assets_1.registerLocalScheme)();
const launcherPath = node_path_1.default.join(__dirname, '..', 'assets', 'launcher.html');
const launcherUrl = (0, node_url_1.pathToFileURL)(launcherPath).href;
let launcher = null;
let remote = null;
let quitting = false;
function launcherForEvent(event) {
    if (quitting || launcher === null || launcher.isDestroyed())
        return null;
    if (event.sender !== launcher.webContents ||
        event.senderFrame === null ||
        event.senderFrame !== launcher.webContents.mainFrame ||
        event.senderFrame.url !== launcherUrl) {
        return null;
    }
    return launcher;
}
const localMode = (0, local_mode_1.installLocalMode)(launcherForEvent);
let readyToQuit = false;
electron_1.app.on('before-quit', (event) => {
    if (readyToQuit)
        return;
    event.preventDefault();
    if (quitting)
        return;
    quitting = true;
    void localMode.close().finally(() => {
        readyToQuit = true;
        electron_1.app.quit();
    });
});
electron_1.app.on('window-all-closed', () => {
    electron_1.app.quit();
});
electron_1.ipcMain.handle('launcher-strings', (event) => {
    if (launcherForEvent(event) === null)
        return null;
    return strings_1.STRINGS.launcher;
});
electron_1.ipcMain.handle('open-hosted-acpc', async (event, value) => {
    if (launcherForEvent(event) === null)
        return strings_1.STRINGS.hostedWindow.windowCannotOpenServer;
    if (remote !== null)
        return strings_1.STRINGS.hostedWindow.alreadyOpen;
    const origin = (0, remote_origin_1.remoteOrigin)(value);
    if (origin === null)
        return strings_1.STRINGS.hostedWindow.invalidOrigin;
    const window = (0, remote_window_1.createRemoteWindow)(origin);
    remote = window;
    window.on('closed', () => {
        remote = null;
        if (!quitting && launcher !== null && !launcher.isDestroyed())
            launcher.show();
    });
    try {
        await window.loadURL(origin);
        if (quitting || window.isDestroyed())
            return strings_1.STRINGS.hostedWindow.windowClosed;
        window.show();
        if (launcher !== null && !launcher.isDestroyed())
            launcher.hide();
        return null;
    }
    catch {
        if (!window.isDestroyed())
            window.destroy();
        return strings_1.STRINGS.hostedWindow.openFailed;
    }
});
electron_1.app
    .whenReady()
    .then(async () => {
    (0, cloud_cache_store_1.sweepCloudCacheTempFiles)();
    launcher = new electron_1.BrowserWindow({
        width: 540,
        height: 590,
        autoHideMenuBar: true,
        webPreferences: {
            preload: node_path_1.default.join(__dirname, 'launcher_preload.js'),
            sandbox: true,
            contextIsolation: true,
            nodeIntegration: false,
            webSecurity: true,
        },
    });
    launcher.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
    launcher.webContents.on('will-navigate', (event) => event.preventDefault());
    launcher.webContents.on('will-redirect', (event) => event.preventDefault());
    launcher.on('closed', () => {
        launcher = null;
        electron_1.app.quit();
    });
    await launcher.loadFile(launcherPath);
})
    .catch(() => {
    process.exitCode = 1;
    electron_1.app.quit();
});
