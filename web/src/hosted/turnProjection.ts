import type { SessionEvent } from './types'

export type ActiveTurn = { id: string; stopping: boolean }
export type SecretTurns = { active: ActiveTurn | null; waiting: number; cancelled: boolean }

export function projectSecretTurns(events: SessionEvent[]): SecretTurns {
  const queued = new Set<string>()
  let active: ActiveTurn | null = null
  let cancelled = false
  for (const event of events) {
    const id = event.turn_id
    if (typeof id !== 'string' || id === '') continue
    switch (event.kind) {
      case 'prompt_queued':
        queued.add(id)
        break
      case 'prompt_submitted':
        queued.delete(id)
        active = { id, stopping: false }
        break
      case 'queued_prompt_discarded':
        queued.delete(id)
        break
      case 'prompt_cancel_requested':
        if (active?.id === id) active = { id, stopping: true }
        break
      case 'prompt_finished':
      case 'prompt_failed':
      case 'prompt_cancelled':
        if (active?.id === id) {
          active = null
          cancelled = event.kind === 'prompt_cancelled'
        }
        break
    }
  }
  return { active, waiting: queued.size, cancelled }
}
