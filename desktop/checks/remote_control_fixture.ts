import type { IncomingMessage, ServerResponse } from 'node:http'
import https from 'node:https'
import type { AddressInfo } from 'node:net'

import { createCertificate } from './certificate'
import { acceptTextSocket } from './text_socket'

export const TOKEN = 'fixture-access-token'
export const EMAIL = 'reader@example.test'
export const CODE = '204816'

type Message = Record<string, unknown>

export const MESSAGE_BYTES = 16 * 1024

export async function openRemoteControlServer() {
  const { key, cert, certPath, remove } = createCertificate()
  const received: Message[] = []
  let accepting = true
  let refusal: string | null = null
  let connection: ReturnType<typeof acceptTextSocket> | null = null
  const allowed = (authorization: string | undefined) =>
    accepting && authorization === `Bearer ${TOKEN}`
  const send = (message: Message) => connection?.send(JSON.stringify(message))

  const signIns: Message[] = []
  const answerSignIn = async (request: IncomingMessage, response: ServerResponse) => {
    const chunks: Buffer[] = []
    for await (const chunk of request) chunks.push(chunk as Buffer)
    const body = JSON.parse(Buffer.concat(chunks).toString()) as Message
    signIns.push({ path: request.url, client: request.headers['x-acpc-client'], ...body })
    const asked = request.url === '/api/auth/otp/request'
    const known = body.email === EMAIL && body.code === CODE
    response.writeHead(asked ? 202 : known ? 200 : 401, { 'content-type': 'application/json' })
    response.end(JSON.stringify(!asked && known ? { email: EMAIL, token: TOKEN } : {}))
  }

  const server = https.createServer({ key, cert }, (request, response) => {
    if (request.method === 'POST') {
      void answerSignIn(request, response)
      return
    }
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
      if (message.type !== 'register') return
      if (refusal === null)
        send({
          type: 'registered',
          work_id: message.id,
          resume_seq: 0,
          max_message_bytes: MESSAGE_BYTES,
        })
      else connection?.refuse(refusal)
      refusal = null
    })
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address() as AddressInfo
  return {
    address: `https://127.0.0.1:${String(port)}`,
    certPath,
    received: (type: string) => received.filter((message) => message.type === type),
    signIns,
    send,
    refuseNextSession: (reason: string) => {
      refusal = reason
    },
    stopReading: () => connection?.stopReading(),
    readOn: () => connection?.readOn(),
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
