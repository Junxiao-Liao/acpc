import type { FormDecision } from '../hosted/formProjection'
import type { PermissionDecision, PermissionStatus } from '../hosted/permissions'
import type { ModelSearchResult, SessionControls, SessionEvent } from '../hosted/types'

export type Reply<T> = { status: number; data: T | null }
export type Summary = { id: string; cwd: string; created_at_ms: number }
export type HarnessLoginConfig = { command: string; args: string[] }
export type Harness = {
  id: string
  command: string
  args: string[]
  env: Record<string, string>
  login: HarnessLoginConfig | null
  consumer_subscription: boolean
}
export type HarnessInput = Omit<Harness, 'id'>
export type RegistryResolution =
  | { kind: 'local_binary'; command: string; args: string[] }
  | {
      kind: 'package_runner'
      runner: string
      package: string
      command: string
      args: string[]
      runner_available: boolean
    }
  | { kind: 'unavailable'; expected_binary: string | null; suggested_args: string[] }
export type RegistryAgentCandidate = {
  id: string
  name: string
  version: string
  description: string
  repository: string | null
  website: string | null
  resolution: RegistryResolution
}
export type RegistryCatalogSnapshot = {
  synced_at_ms: number | null
  agents: RegistryAgentCandidate[]
}
export type HarnessProbeReply =
  | {
      ok: true
      protocol_version: string
      agent_name: string | null
      agent_version: string | null
      summary: string
    }
  | { ok: false; error: string }
export type TierMode = 'solo' | 'two_tier' | 'three_tier'
export type HandoffPolicy = { summarize_with: string; minimum_events: number }
export type LocalSettings = {
  tier_mode: TierMode
  lead_harness: string | null
  lead_model: string | null
  middle_harness: string | null
  middle_model: string | null
  worker_harness: string | null
  worker_model: string | null
  allow_automated_workers: boolean
  handoff: HandoffPolicy | null
  additional_directories: string[]
}
export type FusionProfile = {
  name: string
  tier_mode: TierMode
  lead_harness: string
  lead_model: string | null
  middle_harness: string | null
  middle_model: string | null
  worker_harness: string | null
  worker_model: string | null
}
export type SkillSummary = { name: string; description: string }
export type PromptAccepted = { turn_id: string }
export type LoginStatus =
  | { state: 'pending' }
  | { state: 'awaiting_user'; url?: string; code?: string; message: string }
  | { state: 'succeeded'; message: string }
  | { state: 'failed'; message: string }
export type LoginPoll = { attempt_id: string; status: LoginStatus }
export type CloudCacheSnapshot = {
  origin: string | null
  synced_at_ms: number | null
  projects: Array<{ id: string; title: string }>
  chats: Array<{ id: string; title: string; project_id: string | null }>
}

export type LocalApi = {
  harnesses: () => Promise<Reply<Harness[]>>
  registryCatalog: () => Promise<Reply<RegistryCatalogSnapshot>>
  syncRegistry: () => Promise<Reply<RegistryCatalogSnapshot>>
  probeHarness: (harness: HarnessInput) => Promise<Reply<HarnessProbeReply>>
  saveHarness: (id: string, harness: HarnessInput) => Promise<Reply<null>>
  deleteHarness: (id: string) => Promise<Reply<null>>
  settings: () => Promise<Reply<LocalSettings>>
  saveSettings: (settings: LocalSettings) => Promise<Reply<null>>
  profiles: () => Promise<Reply<FusionProfile[]>>
  saveProfile: (name: string, profile: FusionProfile) => Promise<Reply<null>>
  deleteProfile: (name: string) => Promise<Reply<null>>
  sessions: () => Promise<Reply<Summary[]>>
  skills: () => Promise<Reply<SkillSummary[]>>
  create: (harness: string) => Promise<Reply<{ id: string }>>
  resume: (id: string) => Promise<Reply<{ id: string }>>
  release: (id: string) => Promise<Reply<null>>
  events: (id: string, afterSeq: number) => Promise<Reply<SessionEvent[]>>
  prompt: (id: string, text: string) => Promise<Reply<PromptAccepted>>
  cancelTurn: (id: string, turnId: string) => Promise<Reply<{ requested: boolean }>>
  resolvePermission: (id: string, decisionId: string, decision: PermissionDecision) => Promise<Reply<{ status: PermissionStatus }>>
  resolveForm: (id: string, decisionId: string, decision: FormDecision) => Promise<Reply<{ status: PermissionStatus }>>
  switchHarness: (id: string, harness: string) => Promise<Reply<unknown>>
  controls: (id: string) => Promise<Reply<SessionControls>>
  searchModels: (id: string, query: string) => Promise<Reply<ModelSearchResult>>
  setModel: (id: string, modelId: string) => Promise<Reply<{ model_id: string }>>
  startLogin: (harness: string) => Promise<Reply<LoginPoll>>
  pollLogin: (harness: string, attemptId: string) => Promise<Reply<LoginPoll>>
  notify: (title: string, body: string) => Promise<boolean>
  cloudCache: () => Promise<CloudCacheSnapshot | null>
  bridgeConnect: (sessionId: string, harness: string, hostOrigin: string, token: string) => Promise<{ ok: boolean; error: string | null }>
  bridgeDisconnect: (sessionId: string) => Promise<boolean>
}

declare global {
  interface Window {
    acpcLocal?: LocalApi
  }
}

export function requireSuccess<T>(reply: Reply<T>): Reply<T> {
  if (reply.status < 200 || reply.status >= 300) throw new Error('The local host did not accept the request.')
  return reply
}

export function requireData<T>(reply: Reply<T>): T {
  if (reply.data === null) throw new Error('The local host did not answer as expected.')
  return reply.data
}

export type { SessionEvent }
