const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('acpcLauncher', {
  openHosted: (value) => ipcRenderer.invoke('open-hosted-acpc', value),
  chooseLocal: (key) => ipcRenderer.invoke('choose-local-path', key),
  openLocal: () => ipcRenderer.invoke('open-local-acpc'),
})
