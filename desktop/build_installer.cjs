const path = require('node:path')
const { existsSync } = require('node:fs')
const builder = require('electron-builder')
const { STRINGS } = require('./strings.cjs')

const binaryName = process.platform === 'win32' ? 'acpc-host.exe' : 'acpc-host'
const binary = process.env.ACPC_HOST_BINARY
  ? path.resolve(process.env.ACPC_HOST_BINARY)
  : path.join(__dirname, '..', 'target', 'release', binaryName)
const localUi = path.join(__dirname, '..', 'web', 'local-dist')
const licenseFile = path.join(__dirname, '..', 'LICENSE')

if (!existsSync(binary)) throw new Error(STRINGS.build.releaseHostRequired(binary))
if (!existsSync(localUi)) throw new Error(STRINGS.build.localUiRequired)

const targetPlatform =
  process.platform === 'darwin'
    ? builder.Platform.MAC.createTarget('dmg', builder.Arch.arm64)
    : process.platform === 'win32'
      ? builder.Platform.WINDOWS.createTarget('nsis', builder.Arch.x64)
      : builder.Platform.LINUX.createTarget(['AppImage', 'deb'], builder.Arch.x64)

builder
  .build({
    targets: targetPlatform,
    projectDir: __dirname,
    config: {
      appId: 'io.github.junxiaoliao.acpc',
      productName: 'acpc',
      asar: true,
      npmRebuild: false,
      directories: {
        output: 'release-dist',
      },
      files: [
        '**/*.cjs',
        'launcher.html',
        'launcher.css',
        'launcher.js',
        'package.json',
        '!checks/**',
        '!dist/**',
        '!release-dist/**',
        '!package.cjs',
        '!build_installer.cjs',
        '!playwright.config.cjs',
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
        artifactName: 'acpc-desktop-linux-${arch}.AppImage',
      },
      deb: {
        artifactName: 'acpc-desktop-linux-${arch}.deb',
      },
      mac: {
        category: 'public.app-category.developer-tools',
        identity: null,
      },
      dmg: {
        artifactName: 'acpc-desktop-macos-${arch}.dmg',
      },
      win: {
        signAndEditExecutable: false,
      },
      nsis: {
        oneClick: false,
        allowToChangeInstallationDirectory: true,
        artifactName: 'acpc-desktop-windows-${arch}-setup.exe',
      },
    },
  })
  .then((artifacts) => {
    for (const file of artifacts) {
      console.log(file)
    }
  })
  .catch((error) => {
    console.error(error)
    process.exitCode = 1
  })
