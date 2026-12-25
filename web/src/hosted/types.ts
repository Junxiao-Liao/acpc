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
export type SessionConfigChoice = {
  value: string
  name: string
  description?: string
  group?: string
}
export type SessionConfigOption = {
  id: string
  name: string
  description?: string
  category?: string
  kind:
    | { type: 'select'; current_value: string; options: SessionConfigChoice[] }
    | { type: 'boolean'; current_value: boolean }
}
export type SessionControls = {
  models: SessionModel[]
  current_model?: string
  model_config_id?: string
  config_options: SessionConfigOption[]
  takes_input_during_turn?: boolean
  commands: SessionCommand[]
}
export type WorkspaceFileMatch = { path: string; deprioritized?: boolean }
export type WorkspaceFilesResult = {
  files: WorkspaceFileMatch[]
  truncated?: boolean
  visited?: number
}

export type ModelSearchResult = {
  guidance?: string
  matches: SessionModel[]
  total_available: number
}
export type RemoteWorkSummary = {
  id: string
  title: string
  harness: string
  cwd: string
  origin: 'local' | 'hosted'
  active: boolean
  created_at_ms: number
  last_activity_ms?: number
  controls?: SessionControls
  bridge_capabilities?: string[]
  expires_at_ms?: number
}
export type Conversation = {
  kind: 'cloud' | 'secret' | 'work'
  id: string
  title: string
  origin?: 'local' | 'hosted'
  harness?: string
  cwd?: string
  controls?: SessionControls
  bridge_capabilities?: string[]
  expires_at_ms?: number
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
  source_turn_id?: unknown
  harness_id?: unknown
  model_id?: unknown
}

export type AttemptPreview = {
  status:
    | 'idle'
    | 'starting'
    | 'compacting'
    | 'generating'
    | 'saving'
    | 'saved'
    | 'failed'
    | 'unknown'
  request_id?: string | null
  turn_id?: string | null
  text?: string | null
  head?: number | null
  error?: string | null
}

export type TargetChoice = {
  harness: string
  models: string[]
  default_model?: string | null
}

export type TargetsResponse = {
  targets: TargetChoice[]
  harness: string | null
  model: string | null
  source: 'chat' | 'project' | 'host' | null
  effort?: string | null
  effort_options?: Array<{ value: string; name: string }>
  current_effort?: string | null
}

export type AttentionItem = {
  kind: string
  id: string
  decision_id: string
  type: string
  origin?: string | null
  expires_at_ms?: number | null
}

export type HistoryPage = {
  version: number
  logical_session_id: string
  head: number
  floor: number
  before: number | null
  state: SessionEvent[]
  events: SessionEvent[]
}

export type BridgeSnapshot = {
  version: number
  logical_session_id: string
  head: number
  floor: number
  state: SessionEvent[]
  events: SessionEvent[]
}
