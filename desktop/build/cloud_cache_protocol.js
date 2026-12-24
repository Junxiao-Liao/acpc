"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
exports.parseUrl = parseUrl;
exports.createCloudCacheClient = createCloudCacheClient;
const strings_1 = require("./strings");
function parseUrl(value) {
    try {
        return new URL(value);
    }
    catch {
        return null;
    }
}
function redirected(response) {
    return response.type === 'opaqueredirect' || (response.status >= 300 && response.status < 400);
}
function createCloudCacheClient(remoteSession, origin, requestTag) {
    const tagged = (suffix) => {
        const url = new URL(suffix, origin);
        url.searchParams.set('desktop_cache', requestTag);
        return url.href;
    };
    const fetchJson = async (suffix) => {
        const response = await remoteSession.fetch(tagged(suffix), {
            cache: 'no-store',
            credentials: 'include',
            redirect: 'manual',
        });
        if (redirected(response))
            throw new Error(strings_1.STRINGS.cloudCache.unexpectedRedirect);
        if (!response.ok)
            return { status: response.status, data: null };
        return { status: response.status, data: await response.json() };
    };
    const readSession = async () => {
        try {
            const reply = await fetchJson('/api/auth/session');
            if (reply.status === 401)
                return { kind: 'unauthorized' };
            if (reply.status !== 200 || typeof reply.data !== 'object' || reply.data === null) {
                return { kind: 'error' };
            }
            const email = reply.data.email;
            return typeof email === 'string' && email !== '' ? { kind: 'ok', email } : { kind: 'error' };
        }
        catch {
            return { kind: 'error' };
        }
    };
    return { fetchJson, readSession };
}
