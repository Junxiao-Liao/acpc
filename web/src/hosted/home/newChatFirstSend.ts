import type { Dispatch, SetStateAction } from 'react'
import { draftKey, getDraft, moveDraft } from '../../features/conversation/useDraft'
import { fetchAttempt, HostedError } from '../catalog/api'
import type { AttemptPreview } from '../types'

type PreviewStreamRef = { current: EventSource | null }

function matchPreviewTurn(
  value: AttemptPreview,
  requestId: string,
  expectedTurn: string | null,
): { matched: boolean; expectedTurn: string | null } {
  if (typeof value.request_id === 'string') {
    if (value.request_id !== requestId) return { matched: false, expectedTurn }
    return {
      matched: true,
      expectedTurn: typeof value.turn_id === 'string' ? value.turn_id : expectedTurn,
    }
  }
  return { matched: expectedTurn !== null && value.turn_id === expectedTurn, expectedTurn }
}

function parsePreviewFrame(frame: Event): AttemptPreview | null {
  try {
    return JSON.parse((frame as MessageEvent).data as string) as AttemptPreview
  } catch {
    return null
  }
}

export function watchNewChatFirstPreview(
  previewStreamRef: PreviewStreamRef,
  setFirstPreview: Dispatch<SetStateAction<AttemptPreview | null>>,
  chatId: string,
  requestId: string,
  signal: AbortSignal,
) {
  previewStreamRef.current?.close()
  let expectedTurn: string | null = null
  const stream = new EventSource(`/api/cloud/chats/${encodeURIComponent(chatId)}/preview`)
  previewStreamRef.current = stream
  stream.addEventListener('preview', (frame) => {
    if (signal.aborted) return
    const value = parsePreviewFrame(frame)
    if (value === null) return
    const match = matchPreviewTurn(value, requestId, expectedTurn)
    expectedTurn = match.expectedTurn
    if (!match.matched) return
    if (typeof value.status === 'string' && value.status !== 'idle') setFirstPreview(value)
    if (value.status === 'saved' || value.status === 'failed') {
      stream.close()
      if (previewStreamRef.current === stream) previewStreamRef.current = null
    }
  })
  stream.onerror = () => {
    if (stream.readyState === EventSource.CLOSED && previewStreamRef.current === stream)
      previewStreamRef.current = null
  }
}

export async function reconcileNewChatFirstSend(
  chatId: string,
  requestId: string,
  signal: AbortSignal,
): Promise<'saved' | 'failed' | 'unknown' | 'uncertain'> {
  for (let attempt = 0; attempt < 12; attempt += 1) {
    try {
      if (signal.aborted) return 'uncertain'
      const state = await fetchAttempt(chatId, requestId, signal)
      if (state.status === 'saved') return 'saved'
      if (state.status === 'failed') return 'failed'
      if (state.status === 'unknown') return 'unknown'
    } catch (error) {
      if (error instanceof HostedError && error.status === 404) return 'uncertain'
    }
    await new Promise((resolve) => window.setTimeout(resolve, 500))
  }
  return 'uncertain'
}

export function finishNewChatCreation(
  identity: string,
  draftId: string,
  chatId: string,
  original: string,
  title: string,
  setDraft: (value: string) => void,
  onCreated: (chat: { kind: 'cloud'; id: string; title: string }) => void,
) {
  const targetKey = draftKey(identity, 'cloud', chatId)
  const current = getDraft(draftId)
  if (current !== original && current.trim() !== '' && getDraft(targetKey) === '')
    moveDraft(draftId, targetKey)
  setDraft('')
  onCreated({ kind: 'cloud', id: chatId, title })
}
