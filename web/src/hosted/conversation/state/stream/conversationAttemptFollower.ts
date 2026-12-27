import { failureStatus, fetchAttempt } from '../../../catalog/api'
import type { AttemptPreview, SessionEvent } from '../../../types'
import type { SentMessage } from '../cloudMessages'
import type { ConversationState } from '../useConversationState'
import { attemptIn, isRunning, isSameAttempt, joinedAttempt } from './attemptPreview'

const ASK_AFTER_SILENCE_MS = 2000

const TURN_ENDS = new Set(['prompt_finished', 'prompt_failed', 'prompt_cancelled'])

type AttemptFollowerOptions = {
  id: string
  signal: AbortSignal
  state: Pick<ConversationState, 'eventsRef' | 'cursorRef' | 'setPreview'>
  loadEvents: () => Promise<void>
  openPreviewStream: () => void
  setIdentity: (identity: null) => void
}

const endsTurn = (event: SessionEvent, turn: string): boolean =>
  event.turn_id === turn && TURN_ENDS.has(event.kind)

export function createConversationAttemptFollower({
  id,
  signal,
  state: { eventsRef, cursorRef, setPreview },
  loadEvents,
  openPreviewStream,
  setIdentity,
}: AttemptFollowerOptions) {
  let shown: AttemptPreview | null = null
  let timer: number | null = null

  const hasMoreEvents = ({ head }: AttemptPreview): boolean => (head ?? 0) > cursorRef.current

  const isInChat = (attempt: AttemptPreview): boolean => {
    const { turn_id: turn, status } = attempt
    if (typeof turn === 'string' && eventsRef.current.some((event) => endsTurn(event, turn)))
      return true
    if (isRunning(attempt) || hasMoreEvents(attempt) || status === 'unknown') return false
    return status !== 'failed' || typeof attempt.prompt !== 'string'
  }

  const clearTimer = () => {
    if (timer !== null) window.clearTimeout(timer)
    timer = null
  }

  const show = (attempt: AttemptPreview | null) => {
    if (attempt !== shown) setPreview(attempt)
    shown = attempt
    clearTimer()
    if (attempt !== null && (isRunning(attempt) || hasMoreEvents(attempt)))
      timer = window.setTimeout(() => void askAgain(attempt), ASK_AFTER_SILENCE_MS)
  }

  const attemptUnknown = (error: unknown) => {
    if (signal.aborted) return
    const status = failureStatus(error)
    if (status === 401) setIdentity(null)
    else show(status === 404 ? null : shown)
  }

  const askAgain = async (attempt: AttemptPreview) => {
    if (typeof attempt.request_id === 'string')
      await fetchAttempt(id, attempt.request_id, signal).then(accept, attemptUnknown)
  }

  const showUnsaved = (attempt: AttemptPreview, isSame: boolean) => {
    if (!isSame && isRunning(shown) && !isRunning(attempt)) return
    show(attempt)
    if (!isRunning(attempt) && hasMoreEvents(attempt)) void loadEvents()
  }

  const accept = (value: unknown) => {
    const next = attemptIn(value)
    if (signal.aborted || next === null) return
    const isSame = isSameAttempt(shown, next)
    const attempt = joinedAttempt(isSame ? shown : null, next)
    if (attempt === null) openPreviewStream()
    else if (!isInChat(attempt)) showUnsaved(attempt, isSame)
    else if (isSame) show(null)
  }

  const sent = ({ attempt, text, research }: SentMessage) => {
    if (!isSameAttempt(shown, attempt)) accept({ ...attempt, prompt: text, research })
  }

  const eventsArrived = (): boolean => {
    const isSaved = shown !== null && isInChat(shown)
    if (isSaved) show(null)
    return isSaved
  }

  return { accept, sent, eventsArrived, stop: clearTimer }
}
