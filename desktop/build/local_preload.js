"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
const electron_1 = require("electron");
function request(action, args) {
    return electron_1.ipcRenderer.invoke('local-acpc-request', action, args);
}
electron_1.contextBridge.exposeInMainWorld('acpcLocal', {
    harnesses: () => request('harnesses', []),
    registryCatalog: () => request('registryCatalog', []),
    syncRegistry: () => request('syncRegistry', []),
    probeHarness: (harness, harnessId) => request('probeHarness', harnessId !== undefined && harnessId !== '' ? [harness, harnessId] : [harness]),
    saveHarness: (id, harness) => request('saveHarness', [id, harness]),
    deleteHarness: (id) => request('deleteHarness', [id]),
    settings: () => request('settings', []),
    saveSettings: (settings) => request('saveSettings', [settings]),
    tierTargets: () => request('tierTargets', []),
    setTierPreferences: (body) => request('setTierPreferences', [body]),
    profiles: () => request('profiles', []),
    saveProfile: (name, profile) => request('saveProfile', [name, profile]),
    deleteProfile: (name) => request('deleteProfile', [name]),
    sessions: () => request('sessions', []),
    skills: () => request('skills', []),
    create: (harness) => request('create', [harness]),
    resume: (id) => request('resume', [id]),
    release: (id) => request('release', [id]),
    history: (id, before) => request('history', before === undefined ? [id] : [id, before]),
    events: (id, afterSeq) => request('events', [id, afterSeq]),
    subscribeSession: (id, afterSeq, onEvent, onEnd) => {
        let streamId = null;
        let cancelled = false;
        const earlyEvents = new Map();
        const earlyEnds = new Map();
        const handleEvent = (_event, value) => {
            const msg = value;
            if (msg === null || typeof msg !== 'object' || typeof msg.streamId !== 'string')
                return;
            if (streamId === null) {
                const queued = earlyEvents.get(msg.streamId) ?? [];
                queued.push(msg.event);
                earlyEvents.set(msg.streamId, queued);
            }
            else if (msg.streamId === streamId) {
                onEvent(msg.event);
            }
        };
        const handleEnd = (_event, value) => {
            const msg = value;
            if (msg === null || typeof msg !== 'object' || typeof msg.streamId !== 'string')
                return;
            if (streamId === null) {
                if (typeof msg.status === 'number')
                    earlyEnds.set(msg.streamId, msg.status);
            }
            else if (msg.streamId === streamId &&
                onEnd !== undefined &&
                typeof msg.status === 'number') {
                onEnd(msg.status);
            }
        };
        const clearBuffered = () => {
            earlyEvents.clear();
            earlyEnds.clear();
        };
        const flushBufferedStream = (opened) => {
            streamId = opened;
            for (const event of earlyEvents.get(opened) ?? [])
                onEvent(event);
            const earlyEnd = earlyEnds.get(opened);
            clearBuffered();
            if (earlyEnd !== undefined && onEnd !== undefined)
                onEnd(earlyEnd);
        };
        const handleStreamOpened = (opened) => {
            if (cancelled) {
                clearBuffered();
                if (typeof opened === 'string')
                    void electron_1.ipcRenderer.invoke('local-acpc-stream-close', opened);
                return;
            }
            if (typeof opened !== 'string') {
                clearBuffered();
                onEnd?.(503);
                return;
            }
            flushBufferedStream(opened);
        };
        electron_1.ipcRenderer.on('local-acpc-stream-event', handleEvent);
        electron_1.ipcRenderer.on('local-acpc-stream-end', handleEnd);
        void electron_1.ipcRenderer
            .invoke('local-acpc-stream-open', id, afterSeq)
            .then(handleStreamOpened)
            .catch(() => {
            clearBuffered();
            if (!cancelled)
                onEnd?.(503);
        });
        return () => {
            cancelled = true;
            electron_1.ipcRenderer.off('local-acpc-stream-event', handleEvent);
            electron_1.ipcRenderer.off('local-acpc-stream-end', handleEnd);
            if (streamId !== null) {
                const closingId = streamId;
                streamId = null;
                void electron_1.ipcRenderer.invoke('local-acpc-stream-close', closingId);
            }
        };
    },
    attention: () => request('attention', []),
    form: (id, decisionId) => request('form', [id, decisionId]),
    decisions: (id) => request('decisions', [id]),
    prompt: (id, text) => request('prompt', [id, text]),
    cancelTurn: (id, turnId) => request('cancelTurn', [id, turnId]),
    resolvePermission: (id, decisionId, decision) => request('resolvePermission', [id, decisionId, decision]),
    resolveForm: (id, decisionId, decision) => request('resolveForm', [id, decisionId, decision]),
    switchHarness: (id, harness) => request('switchHarness', [id, harness]),
    controls: (id) => request('controls', [id]),
    searchModels: (id, query) => request('searchModels', [id, query]),
    searchFiles: (id, query) => request('files', [id, query]),
    setModel: (id, modelId) => request('setModel', [id, modelId]),
    setEffort: (id, thoughtLevel) => request('setEffort', [id, thoughtLevel]),
    setMode: (id, modeId) => request('setMode', [id, modeId]),
    startLogin: (harness) => request('startLogin', [harness]),
    pollLogin: (harness, attemptId) => request('pollLogin', [harness, attemptId]),
    notify: (title, body) => electron_1.ipcRenderer.invoke('local-acpc-notify', title, body),
    bridgeConnect: (sessionId, harness, hostOrigin, token) => electron_1.ipcRenderer.invoke('local-acpc-bridge-connect', { sessionId, harness, hostOrigin, token }),
    bridgeDisconnect: (sessionId) => electron_1.ipcRenderer.invoke('local-acpc-bridge-disconnect', sessionId),
    bridgeStatus: (sessionId) => electron_1.ipcRenderer.invoke('local-acpc-bridge-status', sessionId),
});
