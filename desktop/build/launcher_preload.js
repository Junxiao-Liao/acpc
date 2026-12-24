"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
const electron_1 = require("electron");
electron_1.contextBridge.exposeInMainWorld('acpcLauncher', {
    getStrings: () => electron_1.ipcRenderer.invoke('launcher-strings'),
    openHosted: (value) => electron_1.ipcRenderer.invoke('open-hosted-acpc', value),
    chooseLocal: (key) => electron_1.ipcRenderer.invoke('choose-local-path', key),
    openLocal: () => electron_1.ipcRenderer.invoke('open-local-acpc'),
});
