"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
exports.CONTROLS_REFRESHING_COMMANDS = void 0;
exports.fetchBridgeControls = fetchBridgeControls;
exports.executeBridgeCommand = executeBridgeCommand;
exports.CONTROLS_REFRESHING_COMMANDS = new Set([
    'set_model',
    'set_thought_level',
    'set_mode',
    'switch_harness',
]);
function withOptionalTier(body, tier) {
    return typeof tier === 'string' && tier !== '' ? { ...body, tier } : body;
}
function clampFileSearchLimit(rawLimit) {
    const requestedLimit = typeof rawLimit === 'number' && Number.isInteger(rawLimit) ? rawLimit : 30;
    return Math.min(Math.max(requestedLimit, 1), 30);
}
const BRIDGE_COMMAND_HANDLERS = {
    submit_prompt: (sidecar, sessionId, message) => sidecar.request('POST', `/api/sessions/${sessionId}/prompts`, { text: message.text }),
    cancel_turn: (sidecar, sessionId, message) => sidecar.request('POST', `/api/sessions/${sessionId}/turns/${String(message.turn_id)}/cancel`),
    resolve_permission: (sidecar, sessionId, message) => sidecar.request('POST', `/api/sessions/${sessionId}/permissions/${String(message.decision_id)}`, {
        decision: message.decision,
    }),
    get_form: (sidecar, sessionId, message) => sidecar.request('GET', `/api/sessions/${sessionId}/forms/${String(message.decision_id)}`),
    resolve_form: (sidecar, sessionId, message) => sidecar.request('POST', `/api/sessions/${sessionId}/forms/${String(message.decision_id)}`, message.decision),
    switch_harness: (sidecar, sessionId, message) => sidecar.request('POST', `/api/sessions/${sessionId}/switch`, { harness: message.harness }),
    set_model: (sidecar, sessionId, message) => sidecar.request('POST', `/api/sessions/${sessionId}/model`, withOptionalTier({ model_id: message.model_id }, message.tier)),
    set_thought_level: (sidecar, sessionId, message) => sidecar.request('POST', `/api/sessions/${sessionId}/effort`, withOptionalTier({ thought_level: message.thought_level }, message.tier)),
    set_mode: (sidecar, sessionId, message) => sidecar.request('POST', `/api/sessions/${sessionId}/mode`, { mode_id: message.mode_id }),
    search_files: (sidecar, sessionId, message) => {
        const query = typeof message.q === 'string' ? message.q : '';
        const limit = clampFileSearchLimit(message.limit);
        return sidecar.request('GET', `/api/sessions/${sessionId}/files?q=${encodeURIComponent(query)}&limit=${limit}`);
    },
};
async function fetchBridgeControls(sidecar, sessionId) {
    try {
        const reply = await sidecar.request('GET', `/api/sessions/${sessionId}/controls`);
        if (reply.status >= 200 &&
            reply.status < 300 &&
            reply.data !== null &&
            typeof reply.data === 'object') {
            return reply.data;
        }
    }
    catch { }
    return null;
}
async function executeBridgeCommand(sidecar, sessionId, message) {
    if (typeof message.type !== 'string' || !Object.hasOwn(BRIDGE_COMMAND_HANDLERS, message.type)) {
        return null;
    }
    return BRIDGE_COMMAND_HANDLERS[message.type](sidecar, sessionId, message);
}
