import type { AttemptPreview } from '../../../types'

const RUNNING = new Set<AttemptPreview['status']>([
  'waiting',
  'starting',
  'compacting',
  'generating',
  'saving',
])

export const isRunning = (attempt: AttemptPreview | null): boolean =>
  attempt !== null && RUNNING.has(attempt.status)

const isSameId = (one: string | null | undefined, other: string | null | undefined): boolean =>
  typeof one === 'string' && one === other

export const isSameAttempt = (one: AttemptPreview | null, other: AttemptPreview): boolean =>
  isSameId(one?.request_id, other.request_id) || isSameId(one?.turn_id, other.turn_id)

export function attemptIn(value: unknown): AttemptPreview | null {
  if (typeof value !== 'object' || value === null) return null
  const attempt = value as AttemptPreview
  return typeof attempt.status !== 'string' || attempt.status === 'idle' ? null : attempt
}

export function joinedAttempt(
  shown: AttemptPreview | null,
  next: AttemptPreview,
): AttemptPreview | null {
  const prompt = next.prompt ?? shown?.prompt
  if (next.text === undefined || next.text === null) return { ...next, prompt, text: shown?.text }
  if ((next.start ?? 0) === 0) return { ...next, prompt }
  const before = shown?.text ?? ''
  return before.length === next.start ? { ...next, prompt, text: `${before}${next.text}` } : null
}
