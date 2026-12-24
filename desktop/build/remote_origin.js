"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
exports.remoteOrigin = remoteOrigin;
function remoteOrigin(value) {
    if (typeof value !== 'string')
        return null;
    let url;
    try {
        url = new URL(value.trim());
    }
    catch {
        return null;
    }
    if (url.protocol !== 'https:' || url.pathname !== '/' || url.search !== '' || url.hash !== '')
        return null;
    if (url.username !== '' || url.password !== '')
        return null;
    return url.origin;
}
