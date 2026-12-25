import { randomUUID } from 'node:crypto'
import type { IpcMainInvokeEvent } from 'electron'
import { ipcMain } from 'electron'

import type { LocalEntry } from './local_mode'

const isSequence = (value: unknown): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 0

export function installLocalStreams(
  entryFor: (event: IpcMainInvokeEvent) => LocalEntry | null,
): () => void {
  const streams = new Map<string, () => void>()

  const stop = (streamId: string): boolean => {
    const close = streams.get(streamId)
    streams.delete(streamId)
    close?.()
    return close !== undefined
  }

  ipcMain.handle('local-acpc-stream-open', async (event, sessionId: unknown, afterSeq: unknown) => {
    const entry = entryFor(event)
    if (entry === null || typeof sessionId !== 'string' || !isSequence(afterSeq)) return null
    const streamId = randomUUID()
    const send = (channel: string, message: Record<string, unknown>) => {
      if (!entry.window.isDestroyed())
        entry.window.webContents.send(channel, { streamId, sessionId, ...message })
    }
    streams.set(
      streamId,
      entry.sidecar.streamEvents(
        sessionId,
        afterSeq,
        (payload) => send('local-acpc-stream-event', { event: payload }),
        (status) => {
          streams.delete(streamId)
          send('local-acpc-stream-end', { status })
        },
      ),
    )
    return streamId
  })

  ipcMain.handle(
    'local-acpc-stream-close',
    async (event, streamId: unknown) =>
      entryFor(event) !== null && typeof streamId === 'string' && stop(streamId),
  )

  return () => {
    for (const streamId of [...streams.keys()]) stop(streamId)
  }
}
