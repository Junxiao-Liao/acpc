import { existsSync } from 'node:fs'
import path from 'node:path'

import { Arch, build, DIR_TARGET, Platform } from 'electron-builder'

type BuildStrings = {
  build: {
    hostRequired: string
    localUiRequired: string
    releaseHostRequired: (binary: string) => string
  }
}

type HostBinaryResolver = {
  hostBinaryName: (platform?: NodeJS.Platform) => 'acpc-host.exe' | 'acpc-host'
  resolveHostBinaryPath: (
    profile: 'debug' | 'release',
    isPackaged: boolean,
    resourcesPath?: string,
  ) => string
}

const resolver = require('../host_binary_resolver.js') as HostBinaryResolver
const { STRINGS } = require('../strings.js') as { STRINGS: BuildStrings }

const portable = process.argv.includes('--dir')
const projectDir = path.resolve(__dirname, '..', '..')
const binaryName = resolver.hostBinaryName()
const hostOverride = process.env.ACPC_HOST_BINARY
const binary =
  hostOverride !== undefined
    ? path.resolve(hostOverride)
    : resolver.resolveHostBinaryPath(portable ? 'debug' : 'release', false)
const localUi = path.join(projectDir, '..', 'web', 'local-dist')
const licenseFile = path.join(projectDir, '..', 'LICENSE')

if (!existsSync(binary)) {
  throw new Error(portable ? STRINGS.build.hostRequired : STRINGS.build.releaseHostRequired(binary))
}
if (!existsSync(localUi)) throw new Error(STRINGS.build.localUiRequired)

const currentArch =
  process.arch === 'arm64' ? Arch.arm64 : process.arch === 'ia32' ? Arch.ia32 : Arch.x64

const targetPlatform = portable
  ? Platform.current().createTarget(DIR_TARGET, currentArch)
  : process.platform === 'darwin'
    ? Platform.MAC.createTarget('dmg', Arch.arm64)
    : process.platform === 'win32'
      ? Platform.WINDOWS.createTarget('nsis', Arch.x64)
      : Platform.LINUX.createTarget(['AppImage', 'deb'], Arch.x64)

const electronBuilderArchPlaceholder = ['$', '{arch}'].join('')

build({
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
      'assets/icon.png',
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
      icon: 'assets/icon.png',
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
      icon: 'assets/icon.icns',
      category: 'public.app-category.developer-tools',
      identity: null,
    },
    dmg: {
      artifactName: `acpc-desktop-macos-${electronBuilderArchPlaceholder}.dmg`,
    },
    win: {
      icon: 'assets/icon.ico',
      signAndEditExecutable: true,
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
      console.log(file)
    }
  })
  .catch((error: unknown) => {
    console.error(error)
    process.exitCode = 1
  })
