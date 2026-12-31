import type {
  BoardPage,
  PostedToBoard,
  StoredBoard,
} from '../features/conversation/boards/boardTypes'
import type { ResearchRequest } from '../features/conversation/research/researchTypes'
import type {
  PermissionDecision,
  PermissionStatus,
} from '../features/decisions/approvals/permissions'
import type { FormDecision } from '../features/decisions/questions/questionAnswers'
import type { FormView } from '../features/decisions/questions/questionFields'
import type { SignInStatus } from '../features/sign-in/SignInSteps'
import type {
  HistoryPage,
  ModelSearchResult,
  SessionConfigChoice,
  SessionControls,
  SessionEvent,
  SessionModel,
  WorkspaceFilesResult,
} from '../hosted/types'
import { STRINGS } from '../strings'

export type Reply<T> = { status: number; data: T | null; error?: string | null }
export type Continued = 'here' | 'in-its-folder' | 'failed'

export type Summary = {
  id: string
  cwd: string
  created_at_ms: number
  last_activity_ms?: number
  active?: boolean
  working?: boolean
  title?: string
  harness?: string
}
type HarnessLoginConfig = { command: string; args: string[] }
export type Harness = {
  id: string
  command: string
  args: string[]
  env: Record<string, string>
  login: HarnessLoginConfig | null
  consumer_subscription: boolean
  default_model: string | null
  installed?: boolean
  models?: SessionModel[]
  effort_options?: SessionConfigChoice[]
  model_effort_options?: Record<string, SessionConfigChoice[]>
}
export type HarnessInput = Omit<
  Harness,
  'id' | 'installed' | 'models' | 'effort_options' | 'model_effort_options'
>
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
      models?: SessionModel[]
      current_model?: string | null
      effort_options?: SessionConfigChoice[]
      current_effort?: string | null
      session_note?: string | null
      sign_in_required?: boolean
      resolved_command?: string
      resolved_args?: string[]
    }
  | { ok: false; error: string }
export type TierMode = 'solo' | 'two_tier' | 'three_tier'
export type DelegationPolicy = 'flexible' | 'coordinator'
type HandoffPolicy = { summarize_with: string; minimum_events: number }
type StorageSettings = {
  max_sessions?: number
  max_session_age_days?: number
  max_db_bytes?: number
}
export type TierCandidate = {
  harness_id: string
  model_id: string | null
  effort: string | null
  intelligence: number
  note: string | null
}
export type ConcurrencyLimit = {
  harness_id: string
  model_id: string | null
  max_concurrent: number
}
export type TierSetup = {
  tier_mode: TierMode
  lead_harness: string | null
  lead_model: string | null
  lead_effort: string | null
  middle_candidates: TierCandidate[]
  worker_candidates: TierCandidate[]
  concurrency_limits: ConcurrencyLimit[]
  delegation_policy: DelegationPolicy
  delegation_timeout_secs: number
  delegation_include_session_brief: boolean
  allow_automated_workers: boolean
}
export type TierSetupReply = { setup: TierSetup; revision: string }
export type LocalSettings = {
  tier_mode: TierMode
  lead_harness: string | null
  lead_model: string | null
  middle_candidates?: TierCandidate[]
  worker_candidates?: TierCandidate[]
  allow_automated_workers: boolean
  delegation_policy?: DelegationPolicy
  delegation_include_session_brief?: boolean
  approval_mode?: string
  theme?: string
  delegation_timeout_secs?: number
  storage?: StorageSettings
  handoff: HandoffPolicy | null
  additional_directories: string[]
}
type SkillSummary = { name: string; description: string }
type PromptAccepted = { turn_id: string }
type WorkspaceFilesReply = WorkspaceFilesResult
export type LoginStatus = SignInStatus
type LoginPoll = { attempt_id: string; status: LoginStatus }
export type BridgeState =
  'connecting' | 'on' | 'reconnecting' | 'ended' | 'refused' | 'not_accepted' | 'unreachable'
export type BridgeStatus = { state: BridgeState; address: string }
export type RemoteAccount = { address: string; name: string; hasToken: boolean }
export type RemoteAnswer = { ok: boolean; error: string | null }
export type WindowCommand = 'new-session' | 'search' | 'settings' | 'sidebar'
export type LocalApi = {
  harnesses: () => Promise<Reply<Harness[]>>
  registryCatalog: () => Promise<Reply<RegistryCatalogSnapshot>>
  syncRegistry: () => Promise<Reply<RegistryCatalogSnapshot>>
  probeHarness: (harness: HarnessInput, harnessId?: string) => Promise<Reply<HarnessProbeReply>>
  saveHarness: (id: string, harness: HarnessInput) => Promise<Reply<null>>
  renameHarness: (previousId: string, id: string, harness: HarnessInput) => Promise<Reply<null>>
  deleteHarness: (id: string) => Promise<Reply<null>>
  settings: () => Promise<Reply<LocalSettings>>
  saveSettings: (changes: Partial<LocalSettings>) => Promise<Reply<null>>
  tierSetup: () => Promise<Reply<TierSetupReply>>
  saveTierSetup: (setup: TierSetup, expectedRevision: string) => Promise<Reply<TierSetupReply>>
  sessions: () => Promise<Reply<Summary[]>>
  skills: () => Promise<Reply<SkillSummary[]>>
  create: (harness: string) => Promise<Reply<{ id: string }>>
  resume: (id: string) => Promise<Reply<{ id: string; unsent_messages?: string[] }>>
  release: (id: string) => Promise<Reply<null>>
  boards?: (id: string) => Promise<Reply<StoredBoard[]>>
  readBoard?: (id: string, board: string, after: number) => Promise<Reply<BoardPage>>
  postToBoard?: (
    id: string,
    board: string,
    text: string,
    to: readonly string[],
  ) => Promise<Reply<PostedToBoard>>
  history: (id: string, before?: number) => Promise<Reply<HistoryPage>>
  events: (id: string, afterSeq: number) => Promise<Reply<SessionEvent[]>>
  attention?: () => Promise<
    Reply<Array<{ type: string; kind?: string; id?: string; decision_id?: string }>>
  >
  form?: (id: string, decisionId: string) => Promise<Reply<FormView>>
  decisions: (
    id: string,
  ) => Promise<
    Reply<Array<{ type: string; card?: { decision_id?: string; card?: { decision_id?: string } } }>>
  >
  subscribeSession?: (
    id: string,
    afterSeq: number,
    onEvent: (event: SessionEvent) => void,
    onEnd?: (status: number) => void,
  ) => () => void
  prompt: (id: string, text: string, research?: ResearchRequest) => Promise<Reply<PromptAccepted>>
  cancelTurn: (id: string, turnId: string) => Promise<Reply<{ requested: boolean }>>
  resolvePermission: (
    id: string,
    decisionId: string,
    decision: PermissionDecision,
  ) => Promise<Reply<{ status: PermissionStatus }>>
  resolveForm: (
    id: string,
    decisionId: string,
    decision: FormDecision,
  ) => Promise<Reply<{ status: PermissionStatus }>>
  switchHarness: (id: string, harness: string) => Promise<Reply<unknown>>
  controls: (id: string) => Promise<Reply<SessionControls>>
  searchModels: (id: string, query: string) => Promise<Reply<ModelSearchResult>>
  searchFiles?: (id: string, query: string) => Promise<Reply<WorkspaceFilesReply>>
  setModel: (id: string, modelId: string) => Promise<Reply<{ model_id: string }>>
  setEffort: (id: string, thoughtLevel: string) => Promise<Reply<{ thought_level: string }>>
  setMode?: (id: string, modeId: string) => Promise<Reply<{ mode_id: string }>>
  startLogin: (harness: string) => Promise<Reply<LoginPoll>>
  pollLogin: (harness: string, attemptId: string) => Promise<Reply<LoginPoll>>
  cancelLogin: (harness: string, attemptId: string) => Promise<Reply<null>>
  notify: (title: string, body: string) => Promise<boolean>
  workspaceFolder?: () => Promise<string | null>
  openOtherFolder?: () => Promise<void>
  openSessionFolder?: (id: string) => Promise<string | null>
  hasOwnMenu?: () => boolean
  openMenu?: (x: number, y: number) => Promise<void>
  showTheme?: (theme: string) => Promise<boolean>
  watchCommands?: (onCommand: (command: WindowCommand) => void) => () => void
  remoteAccount: () => Promise<RemoteAccount | null>
  signInRemote: (address: string, name: string, password: string) => Promise<RemoteAnswer>
  signInRemoteByToken: (address: string, token: string) => Promise<RemoteAnswer>
  signOutRemote: () => Promise<boolean>
  bridgeConnect: (sessionId: string, harness: string) => Promise<RemoteAnswer>
  bridgeDisconnect: (sessionId: string) => Promise<boolean>
  bridgeStatus: (sessionId: string) => Promise<BridgeStatus | null>
  watchBridge: (sessionId: string, onChange: (status: BridgeStatus | null) => void) => () => void
}

export function hasWorkers(settings: LocalSettings | null): boolean {
  if (settings === null || !settings.allow_automated_workers || settings.tier_mode === 'solo')
    return false
  const { tier_mode, middle_candidates = [], worker_candidates = [] } = settings
  return (
    worker_candidates.length > 0 && (tier_mode !== 'three_tier' || middle_candidates.length > 0)
  )
}

declare global {
  interface Window {
    acpcLocal?: LocalApi
  }
}

export function replyError<T>(reply: Reply<T>, fallback: string): string {
  const detail = typeof reply.error === 'string' ? reply.error.trim() : ''
  return detail !== '' ? detail : fallback
}

export function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message.trim() !== '') return error.message
  return fallback
}

export function requireSuccess<T>(reply: Reply<T>): Reply<T> {
  if (reply.status < 200 || reply.status >= 300) {
    throw new Error(replyError(reply, STRINGS.errors.local.hostRejected))
  }
  return reply
}

export function requireData<T>(reply: Reply<T>): T {
  if (reply.data === null) {
    throw new Error(replyError(reply, STRINGS.errors.local.hostMalformed))
  }
  return reply.data
}

export type { HistoryPage, SessionEvent, SessionModel }
