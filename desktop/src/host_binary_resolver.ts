import path from 'node:path'

import { STRINGS } from './strings'

export function hostBinaryName(
  platform: NodeJS.Platform = process.platform,
): 'acpc-host.exe' | 'acpc-host' {
  return platform === 'win32' ? 'acpc-host.exe' : 'acpc-host'
}

export function resolveHostBinaryPath(
  profile: 'debug' | 'release',
  isPackaged: boolean,
  resourcesPath?: string,
): string {
  const packagedResources =
    resourcesPath ?? (process as NodeJS.Process & { resourcesPath?: string }).resourcesPath
  if (isPackaged) {
    if (packagedResources === undefined) throw new Error(STRINGS.build.packagedResourcesRequired)
    return path.join(packagedResources, hostBinaryName())
  }
  return path.resolve(__dirname, '..', '..', 'target', profile, hostBinaryName())
}

export function resolveUnpackedExecutable(
  distDir: string,
  platform: NodeJS.Platform = process.platform,
): string {
  if (platform === 'win32') return path.join(distDir, 'win-unpacked', 'acpc.exe')
  if (platform === 'darwin') {
    const directory = process.arch === 'arm64' ? 'mac-arm64' : 'mac'
    return path.join(distDir, directory, 'acpc.app', 'Contents', 'MacOS', 'acpc')
  }
  return path.join(distDir, 'linux-unpacked', 'acpc')
}
