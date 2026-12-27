import { STRINGS } from '../../../strings'
import type { AttentionItem, Identity, ListItem } from '../../types'
import { PAGE_LENGTH } from '../listPages'

export class HostedError extends Error {
  constructor(
    readonly status: number,
    readonly retryAfterSeconds: number | null = null,
    readonly reason: string | null = null,
  ) {
    super(STRINGS.errors.hosted.requestFailed)
  }
}

export const failureStatus = (error: unknown): number | null =>
  error instanceof HostedError ? error.status : null

export const failureWithReason = (failure: string, error: unknown): string =>
  error instanceof HostedError && error.reason !== null
    ? STRINGS.errors.because(failure, error.reason)
    : failure

function secondsUntilRetry(response: Response): number | null {
  const seconds = Number(response.headers.get('Retry-After'))
  return seconds > 0 ? seconds : null
}

async function reasonOf(response: Response): Promise<string | null> {
  const isPlainText = response.headers.get('Content-Type')?.startsWith('text/plain')
  return isPlainText ? (await response.text()).trim() || null : null
}

export async function request<T>(
  path: string,
  {
    method = 'GET',
    body,
    signal,
  }: {
    method?: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE'
    body?: unknown
    signal?: AbortSignal
  } = {},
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
  if (!response.ok)
    throw new HostedError(response.status, secondsUntilRetry(response), await reasonOf(response))
  const answer = await response.text()
  return (answer === '' ? undefined : JSON.parse(answer)) as T
}

export function session(signal?: AbortSignal): Promise<Identity> {
  return request<Identity>('/api/auth/session', { signal })
}

export function requestCode(
  email: string,
  signal?: AbortSignal,
): Promise<{ resend_after_seconds: number }> {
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

export function catalogPage<T extends ListItem>(
  path: '/api/cloud/projects' | '/api/cloud/chats',
  options: {
    before?: string | null
    projectId?: string
    signal?: AbortSignal
  } = {},
): Promise<T[]> {
  const params = new URLSearchParams()
  params.set('limit', String(PAGE_LENGTH))
  if (options.before !== undefined && options.before !== null) params.set('before', options.before)
  if (options.projectId !== undefined) params.set('project_id', options.projectId)
  return request<T[]>(`${path}?${params.toString()}`, { signal: options.signal })
}

export function catalogCursor(item: ListItem): string {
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
