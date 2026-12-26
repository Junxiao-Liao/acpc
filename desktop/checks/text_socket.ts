import { createHash } from 'node:crypto'
import type { IncomingMessage } from 'node:http'
import type { Duplex } from 'node:stream'

const ACCEPT_SUFFIX = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11'
const TEXT_FRAME = 0x81
const CLOSE_FRAME = 0x88
const REFUSED = 1008
const TEXT = 1
const CONTINUED = 0
const CLOSE = 8

type Frame = { kind: number; last: boolean; content: Buffer; rest: Buffer }

function payloadSize(data: Buffer): { size: number; start: number } | null {
  const short = data[1] & 0x7f
  if (short < 126) return { size: short, start: 2 }
  if (short === 126) return data.length < 4 ? null : { size: data.readUInt16BE(2), start: 4 }
  return data.length < 10 ? null : { size: Number(data.readBigUInt64BE(2)), start: 10 }
}

function readFrame(data: Buffer): Frame | null {
  if (data.length < 2) return null
  const measured = payloadSize(data)
  if (measured === null) return null
  const { size, start } = measured
  const end = start + 4 + size
  if (data.length < end) return null
  const mask = data.subarray(start, start + 4)
  const content = Buffer.from(data.subarray(start + 4, end))
  for (let at = 0; at < size; at += 1) content[at] ^= mask[at % 4]
  return { kind: data[0] & 0x0f, last: data[0] >= 0x80, content, rest: data.subarray(end) }
}

function textFrame(text: string): Buffer {
  const content = Buffer.from(text)
  const header =
    content.length < 126
      ? Buffer.from([TEXT_FRAME, content.length])
      : Buffer.from([TEXT_FRAME, 126, content.length >> 8, content.length & 0xff])
  return Buffer.concat([header, content])
}

export function acceptTextSocket(
  request: IncomingMessage,
  socket: Duplex,
  onText: (text: string) => void,
): {
  send: (text: string) => void
  refuse: (reason: string) => void
  stopReading: () => void
  readOn: () => void
  drop: () => void
} {
  const accept = createHash('sha1')
    .update(`${request.headers['sec-websocket-key']}${ACCEPT_SUFFIX}`)
    .digest('base64')
  socket.write(
    `HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`,
  )
  let waiting: Buffer = Buffer.alloc(0)
  let begun: Buffer[] = []
  const take = ({ kind, last, content }: Frame) => {
    if (kind === CLOSE) socket.end()
    if (kind !== TEXT && kind !== CONTINUED) return
    begun.push(content)
    if (!last) return
    onText(Buffer.concat(begun).toString('utf8'))
    begun = []
  }
  socket.on('error', () => {})
  socket.on('data', (data: Buffer) => {
    waiting = Buffer.concat([waiting, data])
    for (let frame = readFrame(waiting); frame !== null; frame = readFrame(waiting)) {
      waiting = frame.rest
      take(frame)
    }
  })
  return {
    send: (text) => socket.write(textFrame(text)),
    refuse: (reason) => {
      const content = Buffer.from(`  ${reason}`)
      content.writeUInt16BE(REFUSED)
      socket.write(Buffer.concat([Buffer.from([CLOSE_FRAME, content.length]), content]))
    },
    stopReading: () => socket.pause(),
    readOn: () => socket.resume(),
    drop: () => socket.destroy(),
  }
}
