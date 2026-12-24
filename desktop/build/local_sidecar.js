"use strict";
var __importDefault = (this && this.__importDefault) || function (mod) {
    return (mod && mod.__esModule) ? mod : { "default": mod };
};
Object.defineProperty(exports, "__esModule", { value: true });
exports.launchSidecar = launchSidecar;
const node_child_process_1 = require("node:child_process");
const node_crypto_1 = require("node:crypto");
const node_http_1 = __importDefault(require("node:http"));
const electron_1 = require("electron");
const host_binary_resolver_1 = require("./host_binary_resolver");
const strings_1 = require("./strings");
const MAX_ERROR_BYTES = 4096;
const MAX_STDERR_TAIL_BYTES = 4096;
function parseReadinessLine(line) {
    const match = /^Listening: http:\/\/127\.0\.0\.1:([1-9][0-9]{0,4})\r?\n$/.exec(line);
    if (match === null)
        return null;
    const port = Number(match[1]);
    if (!Number.isInteger(port) || port < 1 || port > 65535)
        return null;
    return `http://127.0.0.1:${port}`;
}
function settleHttpResponse(status, chunks, resolve, reject) {
    const text = Buffer.concat(chunks).toString('utf8').trim();
    if (status < 200 || status >= 300) {
        resolve({ status, data: null, error: text === '' ? null : text });
        return;
    }
    try {
        resolve({ status, data: text === '' ? null : JSON.parse(text) });
    }
    catch (error) {
        reject(error);
    }
}
function emitSseFrame(frame, onEvent) {
    for (const line of frame.split('\n')) {
        if (!line.startsWith('data:'))
            continue;
        const payload = line.slice(5).trim();
        if (payload === '')
            continue;
        try {
            onEvent(JSON.parse(payload));
        }
        catch { }
    }
}
function consumeSseFrames(buffer, onEvent) {
    let remaining = buffer;
    let index = remaining.indexOf('\n\n');
    while (index !== -1) {
        emitSseFrame(remaining.slice(0, index), onEvent);
        remaining = remaining.slice(index + 2);
        index = remaining.indexOf('\n\n');
    }
    return remaining;
}
function readiness(child, signal, exited) {
    return new Promise((resolve, reject) => {
        let buffer = '';
        let settled = false;
        const timeout = setTimeout(() => finish(new Error(strings_1.STRINGS.sidecar.startupTimedOut)), 15_000);
        const onAbort = () => finish(new Error(strings_1.STRINGS.sidecar.startupAborted));
        const onExit = () => finish(new Error(strings_1.STRINGS.sidecar.exitedBeforeReadiness));
        const cleanup = () => {
            clearTimeout(timeout);
            child.stdout.off('data', onData);
            child.stdout.resume();
            signal?.removeEventListener('abort', onAbort);
        };
        const finish = (error, value) => {
            if (settled)
                return;
            settled = true;
            cleanup();
            if (error !== null)
                reject(error);
            else
                resolve(value ?? '');
        };
        const onData = (chunk) => {
            if (settled)
                return;
            buffer += chunk.toString('ascii');
            if (buffer.length > 128) {
                finish(new Error(strings_1.STRINGS.sidecar.unexpectedStartupOutput));
                return;
            }
            const newline = buffer.indexOf('\n');
            if (newline === -1)
                return;
            const origin = parseReadinessLine(buffer.slice(0, newline + 1));
            if (origin === null)
                finish(new Error(strings_1.STRINGS.sidecar.unexpectedStartupOutput));
            else
                finish(null, origin);
        };
        child.stdout.on('data', onData);
        signal?.addEventListener('abort', onAbort, { once: true });
        void exited.then(onExit);
    });
}
async function launchSidecar(paths, signal) {
    const token = (0, node_crypto_1.randomBytes)(32).toString('hex');
    const args = ['--workspace-root', paths.workspace, '--port', '0', '--shutdown-on-stdin-eof'];
    if (paths.data !== null) {
        args.push('--data-dir', paths.data);
    }
    const child = (0, node_child_process_1.spawn)((0, host_binary_resolver_1.resolveHostBinaryPath)('debug', electron_1.app.isPackaged), args, { windowsHide: true });
    let stderrTail = '';
    child.stderr.on('data', (chunk) => {
        stderrTail = (stderrTail + chunk.toString('utf8')).slice(-MAX_STDERR_TAIL_BYTES);
    });
    child.stderr.on('error', () => { });
    const exited = new Promise((resolve) => {
        child.once('error', resolve);
        child.once('close', resolve);
    });
    child.stdin.on('error', () => { });
    let closing = null;
    const close = () => {
        if (closing !== null)
            return closing;
        const closePromise = (async () => {
            child.stdin.end();
            const fallback = setTimeout(() => child.kill(), 90_000);
            try {
                await exited;
            }
            finally {
                clearTimeout(fallback);
            }
        })();
        closing = closePromise;
        return closePromise;
    };
    let origin;
    try {
        const ready = readiness(child, signal, exited);
        child.stdin.write(`${token}\n`);
        origin = await ready;
    }
    catch (error) {
        await close();
        const tail = stderrTail.trim();
        if (error instanceof Error) {
            if (tail !== '' && !error.message.includes(tail))
                error.message = `${error.message}${strings_1.STRINGS.sidecar.stderrTailSeparator}${tail}`;
            throw error;
        }
        const failure = new Error(strings_1.STRINGS.sidecar.startupAborted);
        if (tail !== '')
            failure.message = `${failure.message}${strings_1.STRINGS.sidecar.stderrTailSeparator}${tail}`;
        throw failure;
    }
    if (signal?.aborted) {
        await close();
        throw new Error(strings_1.STRINGS.sidecar.startupAborted);
    }
    const request = (method, pathname, body, timeoutMs = 20_000) => new Promise((resolve, reject) => {
        const headers = { Authorization: `Bearer ${token}` };
        const payload = body === undefined ? undefined : JSON.stringify(body);
        if (payload !== undefined) {
            headers['Content-Type'] = 'application/json';
            headers['Content-Length'] = Buffer.byteLength(payload);
        }
        const call = node_http_1.default.request(origin + pathname, {
            method,
            headers,
            agent: false,
            signal: AbortSignal.timeout(timeoutMs),
        }, (response) => {
            const status = response.statusCode ?? 503;
            if (status === 204) {
                response.resume();
                resolve({ status, data: null });
                return;
            }
            const chunks = [];
            let bytes = 0;
            response.on('data', (chunk) => {
                if (status < 200 || status >= 300) {
                    if (bytes < MAX_ERROR_BYTES) {
                        chunks.push(chunk.subarray(0, MAX_ERROR_BYTES - bytes));
                        bytes += chunk.length;
                    }
                    return;
                }
                chunks.push(chunk);
            });
            response.on('error', reject);
            response.on('end', () => settleHttpResponse(status, chunks, resolve, reject));
        });
        call.on('error', reject);
        call.end(payload);
    });
    const streamEvents = (sessionId, afterSeq, onEvent, onEnd) => {
        let closed = false;
        let buffer = '';
        const call = node_http_1.default.request(`${origin}/api/sessions/${sessionId}/stream?after_seq=${afterSeq}`, {
            method: 'GET',
            headers: {
                Authorization: `Bearer ${token}`,
                Accept: 'text/event-stream',
            },
            agent: false,
        }, (response) => {
            const status = response.statusCode ?? 503;
            if (status < 200 || status >= 300) {
                response.resume();
                if (!closed)
                    onEnd(status);
                return;
            }
            response.setEncoding('utf8');
            response.on('data', (chunk) => {
                if (closed)
                    return;
                buffer = consumeSseFrames(buffer + chunk, onEvent);
            });
            response.on('end', () => {
                if (!closed)
                    onEnd(200);
            });
            response.on('error', () => {
                if (!closed)
                    onEnd(503);
            });
        });
        call.on('error', () => {
            if (!closed)
                onEnd(503);
        });
        call.end();
        return () => {
            closed = true;
            call.destroy();
        };
    };
    return { request, streamEvents, close };
}
