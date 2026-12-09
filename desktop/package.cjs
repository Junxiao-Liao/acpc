const path = require('node:path')
const { packager } = require('@electron/packager')

packager({
  dir: __dirname,
  name: 'acpc',
  executableName: 'acpc',
  out: path.join(__dirname, 'dist'),
  platform: process.platform,
  arch: process.arch,
  asar: true,
  overwrite: true,
  ignore: /^\/(?:checks|dist|node_modules|test-results|playwright-report|package-lock\.json|package\.cjs|playwright\.config\.cjs)(?:\/|$)/,
  extraResource: path.join(__dirname, '..', 'LICENSE'),
}).then((outputs) => {
  if (outputs.length !== 1) throw new Error('expected one native package')
  console.log(outputs[0])
}).catch((error) => {
  console.error(error)
  process.exitCode = 1
})
