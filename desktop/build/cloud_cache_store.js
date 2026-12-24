"use strict";
var __importDefault = (this && this.__importDefault) || function (mod) {
    return (mod && mod.__esModule) ? mod : { "default": mod };
};
Object.defineProperty(exports, "__esModule", { value: true });
exports.scopedCloudCachePath = scopedCloudCachePath;
exports.cleanCloudCacheList = cleanCloudCacheList;
exports.sweepCloudCacheTempFiles = sweepCloudCacheTempFiles;
exports.createCloudCacheStore = createCloudCacheStore;
const node_crypto_1 = __importDefault(require("node:crypto"));
const node_fs_1 = __importDefault(require("node:fs"));
const node_path_1 = __importDefault(require("node:path"));
const electron_1 = require("electron");
function scopedCloudCachePath(origin, email) {
    const digest = node_crypto_1.default.createHash('sha256').update(`${origin}\n${email}`).digest('hex');
    return node_path_1.default.join(electron_1.app.getPath('userData'), `cloud-cache-${digest}.json`);
}
function cleanProject(value) {
    if (typeof value !== 'object' || value === null || Array.isArray(value))
        return null;
    const entry = value;
    if (typeof entry.id !== 'string' || entry.id === '')
        return null;
    if (typeof entry.title !== 'string')
        return null;
    if (typeof entry.created_at_ms !== 'number' ||
        !Number.isSafeInteger(entry.created_at_ms) ||
        entry.created_at_ms < 0)
        return null;
    return { id: entry.id, title: entry.title, created_at_ms: entry.created_at_ms };
}
function cleanChat(value) {
    const project = cleanProject(value);
    if (project === null)
        return null;
    const projectId = value.project_id;
    if (projectId !== undefined && projectId !== null && typeof projectId !== 'string')
        return null;
    return { ...project, project_id: typeof projectId === 'string' ? projectId : null };
}
function cleanCloudCacheList(value, chat) {
    if (!Array.isArray(value) || value.length > 100)
        return null;
    const items = [];
    for (const entry of value) {
        const clean = chat ? cleanChat(entry) : cleanProject(entry);
        if (clean === null)
            return null;
        items.push(clean);
    }
    return items;
}
function sweepCloudCacheTempFiles() {
    const directory = electron_1.app.getPath('userData');
    void node_fs_1.default.promises
        .readdir(directory)
        .then(async (entries) => {
        for (const entry of entries) {
            if (!entry.startsWith('cloud-cache-') || !entry.endsWith('.tmp'))
                continue;
            await node_fs_1.default.promises.rm(node_path_1.default.join(directory, entry), { force: true }).catch(() => { });
        }
    })
        .catch(() => { });
}
function createCloudCacheStore(cacheId) {
    let writes = Promise.resolve();
    const writeSnapshot = (target, snapshot, current) => {
        writes = writes
            .catch(() => { })
            .then(async () => {
            if (target === null)
                return;
            const temporary = `${target}.${process.pid}.${cacheId}.tmp`;
            try {
                if (!current())
                    return;
                await node_fs_1.default.promises.mkdir(node_path_1.default.dirname(target), { recursive: true });
                if (!current())
                    return;
                await node_fs_1.default.promises.writeFile(temporary, JSON.stringify(snapshot), { mode: 0o600 });
                if (!current()) {
                    await node_fs_1.default.promises.rm(temporary, { force: true });
                    return;
                }
                await node_fs_1.default.promises.rename(temporary, target);
            }
            catch {
                await node_fs_1.default.promises.rm(temporary, { force: true }).catch(() => { });
            }
        });
        return writes;
    };
    const removeFile = (target) => {
        if (target === null)
            return;
        writes = writes
            .catch(() => { })
            .then(async () => {
            try {
                const raw = await node_fs_1.default.promises.readFile(target, 'utf8').catch(() => null);
                if (raw !== null) {
                    const parsed = JSON.parse(raw);
                    const parsedCacheId = parsed?.cache_id;
                    if (typeof parsedCacheId === 'string' && parsedCacheId !== cacheId)
                        return;
                }
                await node_fs_1.default.promises.rm(target, { force: true });
            }
            catch { }
        });
    };
    return { writeSnapshot, removeFile };
}
