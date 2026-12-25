import { requestedResearch } from '../research/researchState'
import type { ResearchRequest } from '../research/researchTypes'
import type { SessionEvent } from '../types'

export type ActiveTurn = { id: string; stopping: boolean }

export type WaitingMessage = { turnId: string; text: string; research?: ResearchRequest }

export type TurnState = {
  active: ActiveTurn | null
  waiting: readonly WaitingMessage[]
  cancelled: boolean
}

type Accumulator = {
  waiting: Map<string, WaitingMessage>
  active: ActiveTurn | null
  cancelled: boolean
}

function applyTurnEvent(state: Accumulator, event: SessionEvent, id: string) {
  switch (event.kind) {
    case 'prompt_queued':
      state.waiting.set(id, {
        turnId: id,
        text: typeof event.text === 'string' ? event.text : '',
        research: requestedResearch(event),
      })
      return
    case 'prompt_submitted': {
      const source = event.source_turn_id
      state.waiting.delete(typeof source === 'string' && source !== '' ? source : id)
      state.active = { id, stopping: false }
      return
    }
    case 'queued_prompt_discarded':
      state.waiting.delete(id)
      return
    case 'prompt_cancel_requested':
      if (state.active?.id === id) state.active = { id, stopping: true }
      return
    case 'prompt_finished':
    case 'prompt_failed':
    case 'prompt_cancelled':
      if (state.active?.id !== id) return
      state.active = null
      state.cancelled = event.kind === 'prompt_cancelled'
      return
  }
}

export function turnState(events: readonly SessionEvent[]): TurnState {
  const state: Accumulator = { waiting: new Map(), active: null, cancelled: false }
  for (const event of events)
    if (typeof event.turn_id === 'string' && event.turn_id !== '')
      applyTurnEvent(state, event, event.turn_id)
  return { active: state.active, waiting: [...state.waiting.values()], cancelled: state.cancelled }
}

export const nothingAsked = ({ active, waiting, cancelled }: TurnState): boolean =>
  active === null && waiting.length === 0 && !cancelled
