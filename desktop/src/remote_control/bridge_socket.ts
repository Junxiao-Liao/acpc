import { setTimeout as delay } from 'node:timers/promises'

const MOST_WAITING_BYTES = 4 * 1024 * 1024
const FEW_WAITING_BYTES = 1024 * 1024
const LOOK_AGAIN_MS = 100

export type BridgeWebSocket = {
  readonly readyState: number
  readonly bufferedAmount: number
  send: (data: string) => void
  close: () => void
  addEventListener: {
    (type: 'open' | 'error', listener: () => void): void
    (type: 'close', listener: (event: { reason: string }) => void): void
    (type: 'message', listener: (event: { data: unknown }) => void): void
  }
}

export const NodeWebSocket = WebSocket as unknown as {
  new (url: string, options?: { headers?: Record<string, string> }): BridgeWebSocket
  OPEN: number
}

export async function roomToSend(
  socket: BridgeWebSocket | null,
  isOver: () => boolean,
): Promise<void> {
  if (socket === null || socket.bufferedAmount <= MOST_WAITING_BYTES) return
  while (!isOver() && socket.bufferedAmount > FEW_WAITING_BYTES) await delay(LOOK_AGAIN_MS)
}
