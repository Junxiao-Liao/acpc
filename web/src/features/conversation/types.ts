export type SessionEvent = {
  logical_session_id: string
  seq: number
  kind: string
  follows?: number
  text?: unknown
  update?: unknown
  session_id?: unknown
  card?: unknown
  decision_id?: unknown
  turn_id?: unknown
  source_turn_id?: unknown
  harness_id?: unknown
  model_id?: unknown
  reason?: unknown
  research?: unknown
  decision?: unknown
  outcome?: unknown
  answers?: unknown
  error?: unknown
  receivedAt?: number
}

export type HistoryPage = {
  version: number
  logical_session_id: string
  head: number
  oldest?: number
  floor: number
  before: number | null
  state: SessionEvent[]
  events: SessionEvent[]
  joined?: boolean
}
