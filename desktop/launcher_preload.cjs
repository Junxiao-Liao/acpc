const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('acpcLauncher', {
  openHosted: (value) => ipcRenderer.invoke('open-hosted-acpc', value),
})
