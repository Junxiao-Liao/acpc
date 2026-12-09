export type Identity = { email: string }
export type Metadata = { id: string; title: string; created_at_ms: number }
export type Project = Metadata & { instructions: string }
export type Chat = Metadata & { project_id: string | null }
export type Conversation = { kind: 'cloud' | 'secret'; id: string; title: string }
export type SessionEvent = {
  logical_session_id: string
  seq: number
  kind: string
  text?: unknown
  update?: unknown
  session_id?: unknown
  card?: unknown
  decision_id?: unknown
  turn_id?: unknown
}
