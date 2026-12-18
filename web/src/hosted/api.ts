import type { FormDecision, FormView } from './formProjection'
import type { PermissionDecision, PermissionStatus } from './permissions'
import type {
  AttemptPreview,
  AttentionItem,
  BridgeSnapshot,
  Identity,
  Metadata,
  HistoryPage,
  ModelSearchResult,
  Project,
  ProjectFile,
  RemoteWorkSummary,
  ResearchDepth,
  ResearchEvidence,
  SessionEvent,
  TargetsResponse,
} from './types'

export class HostedError extends Error {
  constructor(readonly status: number) {
    super('Hosted request failed')
  }
}

async function request<T>(
  path: string,
  { method = 'GET', body, signal }: { method?: 'GET' | 'POST' | 'PATCH' | 'DELETE'; body?: unknown; signal?: AbortSignal } = {},
): Promise<T> {
  const response = await fetch(path, {
    method,
    signal,
    credentials: 'same-origin',
    cache: 'no-store',
    redirect: 'error',
    ...(body === undefined
      ? {}
      : { headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }),
  })
  if (!response.ok) throw new HostedError(response.status)
  if (response.status === 204) return undefined as T
  return (await response.json()) as T
}

export function session(signal?: AbortSignal): Promise<Identity> {
  return request<Identity>('/api/auth/session', { signal })
}

export function requestCode(email: string, signal?: AbortSignal): Promise<unknown> {
  return request('/api/auth/otp/request', { method: 'POST', body: { email }, signal })
}

export function verifyCode(email: string, code: string, signal?: AbortSignal): Promise<Identity> {
  return request<Identity>('/api/auth/otp/verify', { method: 'POST', body: { email, code }, signal })
}

export function logout(signal?: AbortSignal): Promise<unknown> {
  return request('/api/auth/logout', { method: 'POST', signal })
}

export function catalogPage<T extends Metadata>(
  path: '/api/cloud/projects' | '/api/cloud/chats',
  options: { before?: string | null; projectId?: string; limit?: number; signal?: AbortSignal } = {},
): Promise<T[]> {
  const params = new URLSearchParams()
  params.set('limit', String(options.limit ?? 50))
  if (options.before !== undefined && options.before !== null) params.set('before', options.before)
  if (options.projectId !== undefined) params.set('project_id', options.projectId)
  return request<T[]>(`${path}?${params.toString()}`, { signal: options.signal })
}

export function catalogCursor(item: Metadata): string {
  return `${item.created_at_ms}:${item.id}`
}

export function conversationPath(selection: { kind: 'cloud' | 'secret' | 'work'; id: string }): string {
  if (selection.kind === 'cloud') return `/api/cloud/chats/${encodeURIComponent(selection.id)}`
  if (selection.kind === 'work') return `/api/works/${encodeURIComponent(selection.id)}`
  return `/api/secret-chats/${encodeURIComponent(selection.id)}`
}

export function fetchEvents(
  selection: { kind: 'cloud' | 'secret' | 'work'; id: string },
  afterSeq: number,
  signal?: AbortSignal,
): Promise<SessionEvent[]> {
  return request<SessionEvent[]>(`${conversationPath(selection)}/events?after_seq=${afterSeq}`, { signal })
}

export function fetchCloudHistory(id: string, before?: number, signal?: AbortSignal): Promise<HistoryPage> {
  const suffix = before === undefined ? '' : `?before=${before}`
  return request<HistoryPage>(`/api/cloud/chats/${encodeURIComponent(id)}/history${suffix}`, { signal })
}

export function fetchWorkSnapshot(id: string, signal?: AbortSignal): Promise<BridgeSnapshot> {
  return request<BridgeSnapshot>(`/api/works/${encodeURIComponent(id)}/snapshot`, { signal })
}

export function submitCloud(
  id: string,
  text: string,
  afterSeq: number,
  requestId: string,
  signal?: AbortSignal,
): Promise<SessionEvent[]> {
  return request<SessionEvent[]>(`/api/cloud/chats/${encodeURIComponent(id)}/prompts`, {
    method: 'POST',
    body: { text, after_seq: afterSeq, request_id: requestId },
    signal,
  })
}

export function fetchAttempt(id: string, requestId: string, signal?: AbortSignal): Promise<AttemptPreview> {
  return request<AttemptPreview>(`/api/cloud/chats/${encodeURIComponent(id)}/attempt?request_id=${encodeURIComponent(requestId)}`, { signal })
}

export function setCloudEffort(id: string, thoughtLevel: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/cloud/chats/${encodeURIComponent(id)}/effort`, { method: 'POST', body: { thought_level: thoughtLevel }, signal })
}

export function fetchChatTargets(id: string, signal?: AbortSignal): Promise<TargetsResponse> {
  return request<TargetsResponse>(`/api/cloud/chats/${encodeURIComponent(id)}/targets`, { signal })
}

export function fetchCloudTargets(signal?: AbortSignal): Promise<TargetsResponse> {
  return request<TargetsResponse>('/api/cloud/targets', { signal })
}

export function fetchAttention(signal?: AbortSignal): Promise<AttentionItem[]> {
  return request<AttentionItem[]>('/api/attention', { signal })
}

export function switchCloudChat(id: string, harness: string, model?: string, signal?: AbortSignal): Promise<SessionEvent[]> {
  return request<SessionEvent[]>(`/api/cloud/chats/${encodeURIComponent(id)}/switch`, {
    method: 'POST',
    body: model ? { harness, model } : { harness },
    signal,
  })
}

export function listCloudResearch(id: string, signal?: AbortSignal): Promise<ResearchEvidence[]> {
  return request<ResearchEvidence[]>(`/api/cloud/chats/${encodeURIComponent(id)}/research`, { signal })
}

export function submitCloudResearch(
  id: string,
  topic: string,
  depth: ResearchDepth,
  afterSeq: number,
  requestId: string,
  signal?: AbortSignal,
): Promise<{ events: SessionEvent[]; evidence: ResearchEvidence }> {
  return request(`/api/cloud/chats/${encodeURIComponent(id)}/research`, {
    method: 'POST',
    body: { topic, depth, after_seq: afterSeq, request_id: requestId },
    signal,
  })
}

export function submitSecret(id: string, text: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/prompts`, {
    method: 'POST',
    body: { text },
    signal,
  })
}

function secretFormPath(id: string, decisionId: string): string {
  return `/api/secret-chats/${encodeURIComponent(id)}/forms/${encodeURIComponent(decisionId)}`
}

export function fetchSecretForm(id: string, decisionId: string, signal?: AbortSignal): Promise<FormView> {
  return request(secretFormPath(id, decisionId), { signal })
}

export function resolveSecretForm(
  id: string,
  decisionId: string,
  decision: FormDecision,
  signal?: AbortSignal,
): Promise<{ status: PermissionStatus }> {
  return request(secretFormPath(id, decisionId), { method: 'POST', body: decision, signal })
}

export function cancelSecretTurn(id: string, turnId: string, signal?: AbortSignal): Promise<{ requested: boolean }> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/turns/${encodeURIComponent(turnId)}/cancel`, {
    method: 'POST',
    signal,
  })
}

export function closeSecret(id: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}`, { method: 'DELETE', signal })
}

export function createProject(
  title: string,
  instructions: string,
  defaults?: { default_harness?: string; default_model?: string },
  signal?: AbortSignal,
): Promise<Project> {
  const body: Record<string, unknown> = { title, instructions }
  if (defaults?.default_harness) body.default_harness = defaults.default_harness
  if (defaults?.default_model) body.default_model = defaults.default_model
  return request<Project>('/api/cloud/projects', { method: 'POST', body, signal })
}

export function updateProject(
  id: string,
  patch: { instructions?: string; default_harness?: string; default_model?: string },
  signal?: AbortSignal,
): Promise<Project> {
  return request<Project>(`/api/cloud/projects/${encodeURIComponent(id)}`, { method: 'PATCH', body: patch, signal })
}

export function listProjectFiles(id: string, signal?: AbortSignal): Promise<ProjectFile[]> {
  return request<ProjectFile[]>(`/api/cloud/projects/${encodeURIComponent(id)}/files`, { signal })
}

export function addProjectFile(id: string, name: string, content: string, signal?: AbortSignal): Promise<ProjectFile> {
  return request<ProjectFile>(`/api/cloud/projects/${encodeURIComponent(id)}/files`, {
    method: 'POST',
    body: { name, content },
    signal,
  })
}

export function deleteProjectFile(projectId: string, fileId: string, signal?: AbortSignal): Promise<void> {
  return request<void>(`/api/cloud/projects/${encodeURIComponent(projectId)}/files/${encodeURIComponent(fileId)}`, {
    method: 'DELETE',
    signal,
  })
}

export function createChat(title: string, projectId: string | null, id: string, signal?: AbortSignal): Promise<{ id: string; title?: string }> {
  return request<{ id: string; title?: string }>('/api/cloud/chats', {
    method: 'POST',
    body: projectId === null ? { title, id } : { title, project_id: projectId, id },
    signal,
  })
}

export function createSecret(signal?: AbortSignal): Promise<{ id: string; expires_at_ms: number }> {
  return request<{ id: string; expires_at_ms: number }>('/api/secret-chats', { method: 'POST', signal })
}

export function fetchSecretStatus(id: string, signal?: AbortSignal): Promise<{ id: string; expires_at_ms: number }> {
  return request<{ id: string; expires_at_ms: number }>(`/api/secret-chats/${encodeURIComponent(id)}/status`, { signal })
}

export function resolveSecretPermission(
  id: string,
  decisionId: string,
  decision: PermissionDecision,
  signal?: AbortSignal,
): Promise<{ status: PermissionStatus }> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/permissions/${encodeURIComponent(decisionId)}`, {
    method: 'POST',
    body: { decision },
    signal,
  })
}

export function listWorks(signal?: AbortSignal): Promise<RemoteWorkSummary[]> {
  return request<RemoteWorkSummary[]>('/api/works', { signal })
}

export function createHostedWork(title: string, signal?: AbortSignal): Promise<RemoteWorkSummary> {
  return request<RemoteWorkSummary>('/api/works', { method: 'POST', body: { title }, signal })
}

export function closeWork(id: string, signal?: AbortSignal): Promise<void> {
  return request<void>(`/api/works/${encodeURIComponent(id)}`, { method: 'DELETE', signal })
}

export function submitWork(id: string, text: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/prompts`, { method: 'POST', body: { text }, signal })
}

export function cancelWorkTurn(id: string, turnId: string, signal?: AbortSignal): Promise<{ requested: boolean }> {
  return request(`/api/works/${encodeURIComponent(id)}/turns/${encodeURIComponent(turnId)}/cancel`, {
    method: 'POST',
    signal,
  })
}

export function resolveWorkPermission(
  id: string,
  decisionId: string,
  decision: PermissionDecision,
  signal?: AbortSignal,
): Promise<{ status: PermissionStatus }> {
  return request(`/api/works/${encodeURIComponent(id)}/permissions/${encodeURIComponent(decisionId)}`, {
    method: 'POST',
    body: { decision },
    signal,
  })
}

export function fetchWorkForm(id: string, decisionId: string, signal?: AbortSignal): Promise<FormView> {
  return request(`/api/works/${encodeURIComponent(id)}/forms/${encodeURIComponent(decisionId)}`, { signal })
}

export function resolveWorkForm(
  id: string,
  decisionId: string,
  decision: FormDecision,
  signal?: AbortSignal,
): Promise<{ status: PermissionStatus }> {
  return request(`/api/works/${encodeURIComponent(id)}/forms/${encodeURIComponent(decisionId)}`, {
    method: 'POST',
    body: decision,
    signal,
  })
}

export function switchWorkHarness(id: string, harness: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/switch`, { method: 'POST', body: { harness }, signal })
}

export function fetchSecretControls(id: string, signal?: AbortSignal): Promise<import('./types').SessionControls> {
  return request<import('./types').SessionControls>(`/api/secret-chats/${encodeURIComponent(id)}/controls`, { signal })
}

export function searchSecretModels(id: string, q: string, signal?: AbortSignal): Promise<ModelSearchResult> {
  return request<ModelSearchResult>(`/api/secret-chats/${encodeURIComponent(id)}/models?q=${encodeURIComponent(q)}`, { signal })
}

export function setSecretModel(id: string, modelId: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/model`, { method: 'POST', body: { model_id: modelId }, signal })
}

export function setSecretEffort(id: string, thoughtLevel: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/effort`, { method: 'POST', body: { thought_level: thoughtLevel }, signal })
}

export function setSecretMode(id: string, modeId: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/mode`, { method: 'POST', body: { mode_id: modeId }, signal })
}

export function searchWorkModels(id: string, q: string, signal?: AbortSignal): Promise<ModelSearchResult> {
  return request<ModelSearchResult>(`/api/works/${encodeURIComponent(id)}/models?q=${encodeURIComponent(q)}`, { signal })
}

export function setWorkModel(id: string, modelId: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/model`, { method: 'POST', body: { model_id: modelId }, signal })
}

export function setWorkMode(id: string, modeId: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/mode`, { method: 'POST', body: { mode_id: modeId }, signal })
}

export function setWorkEffort(id: string, thoughtLevel: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/effort`, { method: 'POST', body: { thought_level: thoughtLevel }, signal })
}

export function fetchVapidKey(signal?: AbortSignal): Promise<{ public_key: string }> {
  return request<{ public_key: string }>('/api/push/vapid-key', { signal })
}

export function registerPushSubscription(
  subscription: { endpoint: string; keys: { p256dh: string; auth: string } },
  signal?: AbortSignal,
): Promise<void> {
  return request<void>('/api/push/subscribe', { method: 'POST', body: subscription, signal })
}

export function unregisterPushSubscription(endpoint: string, signal?: AbortSignal): Promise<void> {
  return request<void>('/api/push/subscribe', { method: 'DELETE', body: { endpoint }, signal })
}
