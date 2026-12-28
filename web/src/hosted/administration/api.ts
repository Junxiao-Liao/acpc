import type { STRINGS } from '../../strings'
import { request } from '../catalog/api'

export type Person = { name: string; admin: boolean; added_at: number }

export const listPeople = (signal?: AbortSignal) =>
  request<Person[]>('/api/admin/people', { signal })

export const addPerson = (name: string, password: string) =>
  request<Person[]>('/api/admin/people', { method: 'POST', body: { name, password } })

export const removePerson = (name: string) =>
  request<Person[]>(`/api/admin/people/${encodeURIComponent(name)}`, { method: 'DELETE' })

export const setPassword = (name: string, password: string) =>
  request<undefined>(`/api/admin/people/${encodeURIComponent(name)}/password`, {
    method: 'PUT',
    body: { password },
  })

export type LogEntry = {
  id: number
  at_ms: number
  level: 'info' | 'warning' | 'error'
  text: string
  details: string
}

export function readLog(part: {
  onlyProblems: boolean
  before?: number
  signal?: AbortSignal
}): Promise<LogEntry[]> {
  const query = new URLSearchParams({ problems: String(part.onlyProblems) })
  if (part.before !== undefined) query.set('before', String(part.before))
  return request<LogEntry[]>(`/api/admin/log?${query}`, { signal: part.signal })
}

export type SpaceLimits = { chat_mb: number; person_mb: number; everybody_mb: number }

type Amount = { used: number; total: number }

export type ServerReport = {
  version: string
  memory: Amount
  disk: Amount
  parts: { name: keyof typeof STRINGS.administration.server.parts; bytes: number }[]
  last_backup_at: number | null
  limits: SpaceLimits
  people: { name: string; bytes: number }[]
}

export const readServer = (signal?: AbortSignal) =>
  request<ServerReport>('/api/admin/server', { signal })

export const changeLimits = (limits: SpaceLimits) =>
  request<ServerReport>('/api/admin/server/limits', { method: 'PUT', body: limits })
