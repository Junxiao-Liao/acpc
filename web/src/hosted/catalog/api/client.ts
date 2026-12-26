import { STRINGS } from '../../../strings'
import type { AttentionItem, Identity, Metadata } from '../../types'

export class HostedError extends Error {
  constructor(
    readonly status: number,
    readonly reason: string,
  ) {
    super(reason === '' ? STRINGS.errors.hosted.requestFailed : reason)
  }
}

export const reasonOf = (error: unknown, fallback: string): string =>
  error instanceof HostedError && error.reason !== '' ? error.reason : fallback

async function refusal(response: Response): Promise<HostedError> {
  const isText = response.headers.get('content-type')?.startsWith('text/plain') === true
  const reason = isText ? await response.text().catch(() => '') : ''
  return new HostedError(response.status, reason.trim())
}

export async function request<T>(
  path: string,
  {
    method = 'GET',
    body,
    signal,
  }: { method?: 'GET' | 'POST' | 'PATCH' | 'DELETE'; body?: unknown; signal?: AbortSignal } = {},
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
  if (!response.ok) throw await refusal(response)
  const answer = await response.text()
  return (answer === '' ? undefined : JSON.parse(answer)) as T
}

export function session(signal?: AbortSignal): Promise<Identity> {
  return request<Identity>('/api/auth/session', { signal })
}

export function requestCode(email: string, signal?: AbortSignal): Promise<unknown> {
  return request('/api/auth/otp/request', { method: 'POST', body: { email }, signal })
}

export function verifyCode(email: string, code: string, signal?: AbortSignal): Promise<Identity> {
  return request<Identity>('/api/auth/otp/verify', {
    method: 'POST',
    body: { email, code },
    signal,
  })
}

export function logout(signal?: AbortSignal): Promise<unknown> {
  return request('/api/auth/logout', { method: 'POST', signal })
}

export function catalogPage<T extends Metadata>(
  path: '/api/cloud/projects' | '/api/cloud/chats',
  options: {
    before?: string | null
    projectId?: string
    limit?: number
    signal?: AbortSignal
  } = {},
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

export function conversationPath(selection: {
  kind: 'cloud' | 'secret' | 'work'
  id: string
}): string {
  if (selection.kind === 'cloud') return `/api/cloud/chats/${encodeURIComponent(selection.id)}`
  if (selection.kind === 'work') return `/api/works/${encodeURIComponent(selection.id)}`
  return `/api/secret-chats/${encodeURIComponent(selection.id)}`
}

export function fetchAttention(signal?: AbortSignal): Promise<AttentionItem[]> {
  return request<AttentionItem[]>('/api/attention', { signal })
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
