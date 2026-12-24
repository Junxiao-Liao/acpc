"use strict";
var __importDefault = (this && this.__importDefault) || function (mod) {
    return (mod && mod.__esModule) ? mod : { "default": mod };
};
Object.defineProperty(exports, "__esModule", { value: true });
exports.PAGE = void 0;
exports.registerLocalScheme = registerLocalScheme;
exports.serveLocalAssets = serveLocalAssets;
const promises_1 = require("node:fs/promises");
const node_path_1 = __importDefault(require("node:path"));
const electron_1 = require("electron");
const SCHEME = 'acpc-local';
const ORIGIN = `${SCHEME}://app`;
exports.PAGE = `${ORIGIN}/desktop-local.html`;
const assetDirectory = () => node_path_1.default.join(electron_1.app.isPackaged
    ? process.resourcesPath
    : node_path_1.default.join(__dirname, '..', '..', 'web'), 'local-dist');
function registerLocalScheme() {
    electron_1.protocol.registerSchemesAsPrivileged([
        {
            scheme: SCHEME,
            privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true },
        },
    ]);
}
function isValidLocalAssetRequest(request, url) {
    return (request.method === 'GET' &&
        url.protocol === `${SCHEME}:` &&
        url.hostname === 'app' &&
        url.port === '' &&
        url.username === '' &&
        url.password === '' &&
        url.search === '');
}
function resolveLocalAsset(pathname) {
    if (pathname === '/desktop-local.html') {
        return {
            file: node_path_1.default.join(assetDirectory(), 'desktop-local.html'),
            contentType: 'text/html; charset=utf-8',
        };
    }
    const asset = /^\/assets\/([A-Za-z0-9_.-]+\.(js|css))$/.exec(pathname);
    if (asset === null)
        return null;
    return {
        file: node_path_1.default.join(assetDirectory(), 'assets', asset[1]),
        contentType: asset[2] === 'js' ? 'text/javascript; charset=utf-8' : 'text/css; charset=utf-8',
    };
}
function serveLocalAssets(localSession) {
    localSession.protocol.handle(SCHEME, async (request) => {
        const url = new URL(request.url);
        if (!isValidLocalAssetRequest(request, url))
            return new Response(null, { status: 404 });
        const resolved = resolveLocalAsset(url.pathname);
        if (resolved === null)
            return new Response(null, { status: 404 });
        try {
            return new Response(new Uint8Array(await (0, promises_1.readFile)(resolved.file)), {
                headers: { 'content-type': resolved.contentType, 'x-content-type-options': 'nosniff' },
            });
        }
        catch {
            return new Response(null, { status: 404 });
        }
    });
    return () => localSession.protocol.unhandle(SCHEME);
}
