import type { ResearchRequest } from '../features/conversation/research/researchTypes'
import type { HistoryPage, SessionEvent } from '../features/conversation/types'

export type { HistoryPage, SessionEvent }

export type Identity = { email: string; admin?: boolean }
export type ListItem = { id: string; created_at_ms: number }
export type Project = ListItem & {
  title: string
  instructions: string
  default_harness?: string | null
  default_model?: string | null
}
export type ProjectFileEntry = {
  id: string
  project_id: string
  name: string
  created_at_ms: number
}
export type ProjectFile = ProjectFileEntry & { content: string }
export type Chat = ListItem & { title: string; project_id: string | null }
export type SessionModel = { id: string; name: string; description?: string }
export type SessionCommand = { name: string; description?: string; input_hint?: string }
export type SessionConfigChoice = {
  value: string
  name: string
  description?: string
  group?: string
}
type SessionConfigOption = {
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
type WorkspaceFileMatch = { path: string; deprioritized?: boolean }
export type WorkspaceFilesResult = {
  files: WorkspaceFileMatch[]
  truncated?: boolean
  scanning?: boolean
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
  computer?: string
  cwd: string
  origin: 'local' | 'hosted'
  active: boolean
  working?: boolean
  created_at_ms: number
  last_activity_ms?: number
  controls?: SessionControls
  bridge_capabilities?: string[]
}
export type SecretSummary = { id: string; title: string | null }
export type Conversation = {
  kind: 'cloud' | 'secret' | 'work'
  id: string
  title: string
  origin?: 'local' | 'hosted'
  harness?: string
  computer?: string
  cwd?: string
  controls?: SessionControls
  bridge_capabilities?: string[]
  offline?: boolean
}

export type AttemptPreview = {
  status:
    | 'idle'
    | 'waiting'
    | 'starting'
    | 'compacting'
    | 'generating'
    | 'saving'
    | 'saved'
    | 'failed'
    | 'cancelled'
    | 'unknown'
  request_id?: string | null
  turn_id?: string | null
  prompt?: string | null
  waiting_behind?: number
  start?: number
  text?: string | null
  head?: number | null
  error?: string | null
  research?: ResearchRequest
  events_start?: number
  events?: readonly Record<string, unknown>[]
  since?: number
}

type TargetChoice = {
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
  kind: Conversation['kind']
  id: string
  decision_id: string
  type: string
  origin?: string | null
}
