const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('acpcLocal', {
  harnesses: () => ipcRenderer.invoke('local-acpc-request', 'harnesses', []),
  sessions: () => ipcRenderer.invoke('local-acpc-request', 'sessions', []),
  create: (harness) => ipcRenderer.invoke('local-acpc-request', 'create', [harness]),
  resume: (id) => ipcRenderer.invoke('local-acpc-request', 'resume', [id]),
  release: (id) => ipcRenderer.invoke('local-acpc-request', 'release', [id]),
  events: (id, afterSeq) => ipcRenderer.invoke('local-acpc-request', 'events', [id, afterSeq]),
  prompt: (id, text) => ipcRenderer.invoke('local-acpc-request', 'prompt', [id, text]),
})
