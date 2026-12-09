import type { FormDecision, FormView } from './formProjection'
import type { PermissionDecision, PermissionStatus } from './permissions'
import type { Identity, Metadata, SessionEvent } from './types'


export class HostedError extends Error {
  constructor(readonly status: number) {
    super('Hosted request failed')
  }
}

async function request<T>(
  path: string,
  { method = 'GET', body, signal }: { method?: 'GET' | 'POST' | 'DELETE'; body?: unknown; signal?: AbortSignal } = {},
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

export async function catalog<T extends Metadata>(
  path: '/api/cloud/projects' | '/api/cloud/chats',
  signal?: AbortSignal,
): Promise<T[]> {
  const items: T[] = []
  let before: string | null = null
  for (;;) {
    const suffix: string = before === null ? '?limit=100' : `?limit=100&before=${encodeURIComponent(before)}`
    const page: T[] = await request<T[]>(path + suffix, { signal })
    items.push(...page)
    if (page.length < 100) return items
    const last: T = page[page.length - 1]
    const cursor: string = `${last.created_at_ms}:${last.id}`
    if (cursor === before) throw new Error('Catalog cursor failed to advance')
    before = cursor
  }
}

export function conversationPath(selection: { kind: 'cloud' | 'secret'; id: string }): string {
  if (selection.kind === 'cloud') return `/api/cloud/chats/${encodeURIComponent(selection.id)}`
  return `/api/secret-chats/${encodeURIComponent(selection.id)}`
}

export function fetchEvents(
  selection: { kind: 'cloud' | 'secret'; id: string },
  afterSeq: number,
  signal?: AbortSignal,
): Promise<SessionEvent[]> {
  return request<SessionEvent[]>(`${conversationPath(selection)}/events?after_seq=${afterSeq}`, { signal })
}

export function submitCloud(id: string, text: string, afterSeq: number, signal?: AbortSignal): Promise<SessionEvent[]> {
  return request<SessionEvent[]>(`/api/cloud/chats/${encodeURIComponent(id)}/prompts`, {
    method: 'POST',
    body: { text, after_seq: afterSeq },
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

export function createProject(title: string, instructions: string, signal?: AbortSignal): Promise<unknown> {
  return request('/api/cloud/projects', { method: 'POST', body: { title, instructions }, signal })
}

export function createChat(title: string, projectId: string | null, signal?: AbortSignal): Promise<{ id: string }> {
  return request<{ id: string }>('/api/cloud/chats', {
    method: 'POST',
    body: projectId === null ? { title } : { title, project_id: projectId },
    signal,
  })
}

export function createSecret(signal?: AbortSignal): Promise<{ id: string }> {
  return request<{ id: string }>('/api/secret-chats', { method: 'POST', signal })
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
