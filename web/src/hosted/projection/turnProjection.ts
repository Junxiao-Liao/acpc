import type { SessionEvent } from '../types'

export type ActiveTurn = { id: string; stopping: boolean }
export type SecretTurns = { active: ActiveTurn | null; waiting: number; cancelled: boolean }

export function projectSecretTurns(events: SessionEvent[]): SecretTurns {
  const queued = new Set<string>()
  let activeId: string | null = null
  let stopping = false
  let cancelled = false
  for (const event of events) {
    const id = event.turn_id
    if (typeof id !== 'string' || id === '') continue
    switch (event.kind) {
      case 'prompt_queued':
        queued.add(id)
        break
      case 'prompt_submitted': {
        const sourceId = typeof event.source_turn_id === 'string' && event.source_turn_id !== '' ? event.source_turn_id : id
        queued.delete(sourceId)
        activeId = id
        stopping = false
        break
      }
      case 'queued_prompt_discarded':
        queued.delete(id)
        break
      case 'prompt_cancel_requested':
        if (activeId === id) stopping = true
        break
      case 'prompt_finished':
      case 'prompt_failed':
      case 'prompt_cancelled':
        if (activeId === id) {
          activeId = null
          cancelled = event.kind === 'prompt_cancelled'
        }
        break
    }
  }
  return { active: activeId === null ? null : { id: activeId, stopping }, waiting: queued.size, cancelled }
}
