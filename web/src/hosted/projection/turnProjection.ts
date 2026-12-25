import type { SessionEvent } from '../types'

export type ActiveTurn = { id: string; stopping: boolean }
export type SecretTurns = { active: ActiveTurn | null; waiting: number; cancelled: boolean }

type TurnAccumulator = {
  queued: Set<string>
  activeId: string | null
  stopping: boolean
  cancelled: boolean
}

function applyTurnEvent(state: TurnAccumulator, event: SessionEvent, id: string) {
  switch (event.kind) {
    case 'prompt_queued':
      state.queued.add(id)
      return
    case 'prompt_submitted': {
      const sourceId =
        typeof event.source_turn_id === 'string' && event.source_turn_id !== ''
          ? event.source_turn_id
          : id
      state.queued.delete(sourceId)
      state.activeId = id
      state.stopping = false
      return
    }
    case 'queued_prompt_discarded':
      state.queued.delete(id)
      return
    case 'prompt_cancel_requested':
      if (state.activeId === id) state.stopping = true
      return
    case 'prompt_finished':
    case 'prompt_failed':
    case 'prompt_cancelled':
      if (state.activeId !== id) return
      state.activeId = null
      state.cancelled = event.kind === 'prompt_cancelled'
      return
  }
}

export function projectSecretTurns(events: SessionEvent[]): SecretTurns {
  const state: TurnAccumulator = {
    queued: new Set(),
    activeId: null,
    stopping: false,
    cancelled: false,
  }
  for (const event of events) {
    if (typeof event.turn_id !== 'string' || event.turn_id === '') continue
    applyTurnEvent(state, event, event.turn_id)
  }
  return {
    active: state.activeId === null ? null : { id: state.activeId, stopping: state.stopping },
    waiting: state.queued.size,
    cancelled: state.cancelled,
  }
}

export const nothingAsked = ({ active, waiting, cancelled }: SecretTurns): boolean =>
  active === null && waiting === 0 && !cancelled
