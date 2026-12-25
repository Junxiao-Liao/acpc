import { contextBridge, ipcRenderer } from 'electron'

const listen = (channel: string, onMessage: () => void) => {
  const handle = () => onMessage()
  ipcRenderer.on(channel, handle)
  return () => {
    ipcRenderer.off(channel, handle)
  }
}

contextBridge.exposeInMainWorld('acpcLauncher', {
  recent: () => ipcRenderer.invoke('launcher-recent'),
  openFolder: (folder?: string) => ipcRenderer.invoke('launcher-open-folder', folder),
  connect: (address: string) => ipcRenderer.invoke('launcher-connect', address),
  forget: (item: string) => ipcRenderer.invoke('launcher-forget', item),
  chooseDataFolder: () => ipcRenderer.invoke('launcher-choose-data-folder'),
  shareData: () => ipcRenderer.invoke('launcher-use-shared-data'),
  watchShown: (onShown: () => void) => listen('launcher-shown', onShown),
  watchServerQuestion: (onAsk: () => void) => listen('launcher-ask-for-server', onAsk),
})
