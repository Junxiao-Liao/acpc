import { spawn } from 'node:child_process'
import { once } from 'node:events'

export default async function openHiddenDisplay(): Promise<(() => Promise<void>) | undefined> {
  if (process.platform !== 'linux') return undefined
  const number = `:${100 + (process.pid % 50_000)}`
  const server = spawn(
    'Xvfb',
    [
      number,
      '-displayfd',
      '3',
      '-screen',
      '0',
      '1920x1080x24',
      '-nolisten',
      'tcp',
      '-listen',
      'local',
    ],
    { stdio: ['ignore', 'ignore', 'pipe', 'pipe'] },
  )
  let problem = ''
  server.stderr?.on('data', (text) => {
    problem += text
  })
  await new Promise<void>((resolve, reject) => {
    server.stdio[3]?.once('data', () => resolve())
    server.once('error', (error) =>
      reject(new Error(`The desktop checks need Xvfb for a hidden display: ${error.message}`)),
    )
    server.once('exit', (code) =>
      reject(new Error(`Xvfb ended with ${code} before it had a display: ${problem}`)),
    )
  })
  process.env.DISPLAY = number
  process.env.XDG_SESSION_TYPE = 'x11'
  delete process.env.WAYLAND_DISPLAY
  return async () => {
    if (server.exitCode !== null || server.signalCode !== null) return
    const ended = once(server, 'exit')
    server.kill()
    await ended
  }
}
