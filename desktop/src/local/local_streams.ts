import { randomUUID } from 'node:crypto'
import type { IpcMainInvokeEvent } from 'electron'
import { ipcMain } from 'electron'

import type { LocalEntry } from './open_folders'

const isSequence = (value: unknown): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 0

export function installLocalStreams(
  entryFor: (event: IpcMainInvokeEvent) => LocalEntry | null,
): void {
  ipcMain.handle('local-acpc-stream-open', async (event, sessionId: unknown, afterSeq: unknown) => {
    const entry = entryFor(event)
    if (entry === null || typeof sessionId !== 'string' || !isSequence(afterSeq)) return null
    const { window, sidecar, streams } = entry
    const streamId = randomUUID()
    const send = (channel: string, message: Record<string, unknown>) => {
      if (!window.isDestroyed())
        window.webContents.send(channel, { streamId, sessionId, ...message })
    }
    streams.set(
      streamId,
      sidecar.streamEvents(
        sessionId,
        afterSeq,
        async (payload) => send('local-acpc-stream-event', { event: payload }),
        (status) => {
          streams.delete(streamId)
          send('local-acpc-stream-end', { status })
        },
      ),
    )
    return streamId
  })

  ipcMain.handle('local-acpc-stream-close', async (event, streamId: unknown) => {
    const streams = entryFor(event)?.streams
    if (streams === undefined || typeof streamId !== 'string') return false
    streams.get(streamId)?.()
    return streams.delete(streamId)
  })
}
