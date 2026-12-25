import { STRINGS } from '../../strings'
import { createChat, HostedError } from '../catalog/api'
import { finishNewChatCreation, reconcileNewChatFirstSend } from './newChatFirstSend'

export type CreatedChat = { id: string; requestId: string; text: string; title: string }

export function suggestedChatTitle(text: string): string {
  return text.split(/\s+/).filter(Boolean).slice(0, 7).join(' ').slice(0, 80)
}

function createErrorNotice(error: unknown, setIdentity: (identity: null) => void): string | null {
  if (!(error instanceof HostedError)) return STRINGS.works.newChat.creationOutcomeUncertain
  if (error.status === 401) {
    setIdentity(null)
    return null
  }
  if (error.status === 413) return STRINGS.works.newChat.firstMessageTooLarge
  if (error.status === 503) return STRINGS.errors.hosted.runtimeUnavailable
  if (error.status === 409) return STRINGS.works.newChat.firstReplySaving
  return STRINGS.errors.hosted.createOrSendSavedChat
}

export async function ensureCreatedChat(params: {
  createdRef: { current: CreatedChat | null }
  createIdRef: { current: string | null }
  creatingRef: { current: boolean }
  title: string | null
  text: string
  projectId: string | null
  signal: AbortSignal
}): Promise<CreatedChat | null> {
  const existing = params.createdRef.current
  if (existing !== null) {
    if (existing.text === params.text) return existing
    const updated = { ...existing, requestId: crypto.randomUUID(), text: params.text }
    params.createdRef.current = updated
    return updated
  }
  if (params.creatingRef.current) return null
  params.creatingRef.current = true
  try {
    if (params.createIdRef.current === null) params.createIdRef.current = crypto.randomUUID()
    const requestedTitle =
      params.title ?? (suggestedChatTitle(params.text) || STRINGS.works.newChat.defaultTitle)
    const chat = await createChat(
      requestedTitle,
      params.projectId,
      params.createIdRef.current,
      params.signal,
    )
    if (params.signal.aborted) return null
    const created = {
      id: chat.id,
      requestId: crypto.randomUUID(),
      text: params.text,
      title: chat.title ?? requestedTitle,
    }
    params.createdRef.current = created
    return created
  } finally {
    params.creatingRef.current = false
  }
}

export async function handleNewChatSendError(params: {
  error: unknown
  createdRef: { current: CreatedChat | null }
  identity: string
  draftId: string
  original: string
  signal: AbortSignal
  setDraft: (value: string) => void
  onCreated: (chat: { kind: 'cloud'; id: string; title: string }) => void
  setNotice: (message: string) => void
  setIdentity: (identity: null) => void
}): Promise<boolean> {
  const created = params.createdRef.current
  const uncertain =
    created !== null &&
    (!(params.error instanceof HostedError) ||
      params.error.status >= 500 ||
      params.error.status === 409)
  if (uncertain) {
    const outcome = await reconcileNewChatFirstSend(created.id, created.requestId, params.signal)
    if (params.signal.aborted) return false
    if (outcome === 'saved') {
      finishNewChatCreation(
        params.identity,
        params.draftId,
        created.id,
        params.original,
        created.title,
        params.setDraft,
        params.onCreated,
      )
      return true
    }
    if (outcome === 'failed') {
      params.createdRef.current = { ...created, requestId: crypto.randomUUID() }
      params.setNotice(STRINGS.works.newChat.firstTurnFailed)
    } else if (outcome === 'unknown') params.setNotice(STRINGS.works.newChat.firstSendUnknown)
    else params.setNotice(STRINGS.works.newChat.firstSendUncertain)
    return false
  }
  const notice = createErrorNotice(params.error, params.setIdentity)
  if (notice !== null) params.setNotice(notice)
  return false
}
