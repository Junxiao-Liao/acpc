import type { FormDecision } from '../hosted/formProjection'
import type { PermissionDecision, PermissionStatus } from '../hosted/permissions'
import type { ModelSearchResult, SessionControls, SessionEvent } from '../hosted/types'

export type Reply<T> = { status: number; data: T | null }
export type Summary = { id: string; cwd: string; created_at_ms: number }
export type Harness = { id: string }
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
