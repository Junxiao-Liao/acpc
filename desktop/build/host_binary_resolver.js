"use strict";
var __importDefault = (this && this.__importDefault) || function (mod) {
    return (mod && mod.__esModule) ? mod : { "default": mod };
};
Object.defineProperty(exports, "__esModule", { value: true });
exports.hostBinaryName = hostBinaryName;
exports.resolveHostBinaryPath = resolveHostBinaryPath;
exports.resolveUnpackedExecutable = resolveUnpackedExecutable;
const node_path_1 = __importDefault(require("node:path"));
const strings_1 = require("./strings");
function hostBinaryName(platform = process.platform) {
    return platform === 'win32' ? 'acpc-host.exe' : 'acpc-host';
}
function resolveHostBinaryPath(profile, isPackaged, resourcesPath) {
    const packagedResources = resourcesPath ?? process.resourcesPath;
    if (isPackaged) {
        if (packagedResources === undefined)
            throw new Error(strings_1.STRINGS.build.packagedResourcesRequired);
        return node_path_1.default.join(packagedResources, hostBinaryName());
    }
    return node_path_1.default.resolve(__dirname, '..', '..', 'target', profile, hostBinaryName());
}
function resolveUnpackedExecutable(distDir, platform = process.platform) {
    if (platform === 'win32')
        return node_path_1.default.join(distDir, 'win-unpacked', 'acpc.exe');
    if (platform === 'darwin') {
        const directory = process.arch === 'arm64' ? 'mac-arm64' : 'mac';
        return node_path_1.default.join(distDir, directory, 'acpc.app', 'Contents', 'MacOS', 'acpc');
    }
    return node_path_1.default.join(distDir, 'linux-unpacked', 'acpc');
}
