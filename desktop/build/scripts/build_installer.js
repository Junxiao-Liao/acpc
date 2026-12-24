"use strict";
var __importDefault = (this && this.__importDefault) || function (mod) {
    return (mod && mod.__esModule) ? mod : { "default": mod };
};
Object.defineProperty(exports, "__esModule", { value: true });
const node_fs_1 = require("node:fs");
const node_path_1 = __importDefault(require("node:path"));
const electron_builder_1 = require("electron-builder");
const resolver = require('../host_binary_resolver.js');
const { STRINGS } = require('../strings.js');
const portable = process.argv.includes('--dir');
const projectDir = node_path_1.default.resolve(__dirname, '..', '..');
const binaryName = resolver.hostBinaryName();
const hostOverride = process.env.ACPC_HOST_BINARY;
const binary = hostOverride !== undefined
    ? node_path_1.default.resolve(hostOverride)
    : resolver.resolveHostBinaryPath(portable ? 'debug' : 'release', false);
const localUi = node_path_1.default.join(projectDir, '..', 'web', 'local-dist');
const licenseFile = node_path_1.default.join(projectDir, '..', 'LICENSE');
if (!(0, node_fs_1.existsSync)(binary)) {
    throw new Error(portable ? STRINGS.build.hostRequired : STRINGS.build.releaseHostRequired(binary));
}
if (!(0, node_fs_1.existsSync)(localUi))
    throw new Error(STRINGS.build.localUiRequired);
const currentArch = process.arch === 'arm64' ? electron_builder_1.Arch.arm64 : process.arch === 'ia32' ? electron_builder_1.Arch.ia32 : electron_builder_1.Arch.x64;
const targetPlatform = portable
    ? electron_builder_1.Platform.current().createTarget(electron_builder_1.DIR_TARGET, currentArch)
    : process.platform === 'darwin'
        ? electron_builder_1.Platform.MAC.createTarget('dmg', electron_builder_1.Arch.arm64)
        : process.platform === 'win32'
            ? electron_builder_1.Platform.WINDOWS.createTarget('nsis', electron_builder_1.Arch.x64)
            : electron_builder_1.Platform.LINUX.createTarget(['AppImage', 'deb'], electron_builder_1.Arch.x64);
const electronBuilderArchPlaceholder = ['$', '{arch}'].join('');
(0, electron_builder_1.build)({
    targets: targetPlatform,
    projectDir,
    config: {
        appId: 'io.github.junxiaoliao.acpc',
        productName: 'acpc',
        asar: true,
        npmRebuild: false,
        directories: {
            output: portable ? 'dist' : 'release-dist',
        },
        files: [
            'build/**',
            'assets/launcher.html',
            'assets/launcher.css',
            'package.json',
            '!src/**',
            '!scripts/**',
            '!checks/**',
            '!dist/**',
            '!release-dist/**',
            '!node_modules/**',
            '!package-lock.json',
            '!playwright.config.cjs',
            '!tsconfig*.json',
        ],
        extraResources: [
            { from: licenseFile, to: 'LICENSE' },
            { from: binary, to: binaryName },
            { from: localUi, to: 'local-dist' },
        ],
        linux: {
            category: 'Development',
            executableName: 'acpc',
            maintainer: 'Junxiao-Liao <noreply@github.com>',
        },
        appImage: {
            artifactName: `acpc-desktop-linux-${electronBuilderArchPlaceholder}.AppImage`,
        },
        deb: {
            artifactName: `acpc-desktop-linux-${electronBuilderArchPlaceholder}.deb`,
        },
        mac: {
            category: 'public.app-category.developer-tools',
            identity: null,
        },
        dmg: {
            artifactName: `acpc-desktop-macos-${electronBuilderArchPlaceholder}.dmg`,
        },
        win: {
            signAndEditExecutable: false,
        },
        nsis: {
            oneClick: false,
            allowToChangeInstallationDirectory: true,
            artifactName: `acpc-desktop-windows-${electronBuilderArchPlaceholder}-setup.exe`,
        },
    },
})
    .then((artifacts) => {
    for (const file of artifacts) {
        console.log(file);
    }
})
    .catch((error) => {
    console.error(error);
    process.exitCode = 1;
});
