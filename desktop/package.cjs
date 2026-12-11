const path = require('node:path')
const { existsSync } = require('node:fs')
const { packager } = require('@electron/packager')

const binary = path.join(__dirname, '..', 'target', 'debug', process.platform === 'win32' ? 'acpc-host.exe' : 'acpc-host')
const localUi = path.join(__dirname, '..', 'web', 'local-dist')
if (!existsSync(binary)) throw new Error('build the host first: cargo build --locked -p acpc-host-server')
if (!existsSync(localUi)) throw new Error('build the local UI first: cd web && npm run build:desktop')

packager({
  dir: __dirname,
  name: 'acpc',
  executableName: 'acpc',
  out: path.join(__dirname, 'dist'),
  platform: process.platform,
  arch: process.arch,
  asar: true,
  overwrite: true,
  ignore: /^\/(?:checks|dist|release-dist|node_modules|test-results|playwright-report|package-lock\.json|package\.cjs|build_installer\.cjs|playwright\.config\.cjs)(?:\/|$)/,
  extraResource: [path.join(__dirname, '..', 'LICENSE'), binary, localUi],
}).then((outputs) => {
  if (outputs.length !== 1) throw new Error('expected one native package')
  console.log(outputs[0])
}).catch((error) => {
  console.error(error)
  process.exitCode = 1
})
