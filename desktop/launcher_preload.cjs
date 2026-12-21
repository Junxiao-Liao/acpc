const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('acpcLauncher', {
  getStrings: () => ipcRenderer.invoke('launcher-strings'),
  openHosted: (value) => ipcRenderer.invoke('open-hosted-acpc', value),
  chooseLocal: (key) => ipcRenderer.invoke('choose-local-path', key),
  openLocal: () => ipcRenderer.invoke('open-local-acpc'),
})
