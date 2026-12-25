import https from 'node:https'
import type { AddressInfo } from 'node:net'

import { createCertificate } from './certificate'
import { acceptTextSocket } from './text_socket'

export const TOKEN = 'fixture-access-token'

type Message = Record<string, unknown>

export async function openRemoteControlServer() {
  const { key, cert, certPath, remove } = createCertificate()
  const received: Message[] = []
  let accepting = true
  let connection: ReturnType<typeof acceptTextSocket> | null = null
  const allowed = (authorization: string | undefined) =>
    accepting && authorization === `Bearer ${TOKEN}`
  const send = (message: Message) => connection?.send(JSON.stringify(message))

  const server = https.createServer({ key, cert }, (request, response) => {
    response.writeHead(allowed(request.headers.authorization) ? 200 : 401, {
      'content-type': 'application/json',
    })
    response.end('{}')
  })
  server.on('upgrade', (request, socket) => {
    if (!allowed(request.headers.authorization)) {
      socket.end('HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n')
      return
    }
    connection = acceptTextSocket(request, socket, (text) => {
      const message = JSON.parse(text) as Message
      received.push(message)
      if (message.type === 'register')
        send({ type: 'registered', work_id: message.id, resume_seq: 0 })
    })
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address() as AddressInfo
  return {
    address: `https://127.0.0.1:${String(port)}`,
    certPath,
    received: (type: string) => received.filter((message) => message.type === type),
    send,
    drop: () => connection?.drop(),
    refuseFromNow: () => {
      accepting = false
      connection?.drop()
    },
    close: async () => {
      connection?.drop()
      server.closeAllConnections()
      await new Promise<void>((resolve) => server.close(() => resolve()))
      remove()
    },
  }
}
