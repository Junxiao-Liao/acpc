import { contextBridge, ipcRenderer } from 'electron'

contextBridge.exposeInMainWorld('acpcLauncher', {
  getStrings: () => ipcRenderer.invoke('launcher-strings'),
  openHosted: (value: string) => ipcRenderer.invoke('open-hosted-acpc', value),
  chooseLocal: (key: 'data' | 'workspace') => ipcRenderer.invoke('choose-local-path', key),
  openLocal: () => ipcRenderer.invoke('open-local-acpc'),
})
