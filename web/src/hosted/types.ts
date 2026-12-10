export type Identity = { email: string }
export type Metadata = { id: string; title: string; created_at_ms: number }
export type Project = Metadata & {
  instructions: string
  default_harness?: string | null
  default_model?: string | null
}
export type ProjectFile = {
  id: string
  project_id: string
  name: string
  content: string
  created_at_ms: number
}
export type Chat = Metadata & { project_id: string | null }
export type SessionModel = { id: string; name: string; description?: string }
export type SessionCommand = { name: string; description?: string; input_hint?: string }
export type SessionControls = {
  models: SessionModel[]
  current_model?: string
  commands: SessionCommand[]
  supports_research: boolean
}
export type ModelSearchResult = {
  guidance?: string
  matches: SessionModel[]
  total_available: number
}
export type ResearchDepth = 'quick' | 'standard' | 'deep'
export type ResearchEvidence = {
  id: string
  chat_id: string
  depth: string
  topic: string
  summary: string
  created_at_ms: number
}
export type RemoteWorkSummary = {
  id: string
  title: string
  harness: string
  cwd: string
  origin: 'local' | 'hosted'
  active: boolean
  created_at_ms: number
  controls?: SessionControls
}
export type Conversation = {
  kind: 'cloud' | 'secret' | 'work'
  id: string
  title: string
  origin?: 'local' | 'hosted'
  harness?: string
  cwd?: string
}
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
