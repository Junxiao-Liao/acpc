import type { STRINGS } from '../../strings'
import { request } from '../catalog/api'

export type Person = { email: string; admin: boolean; added_at?: number }

export const listPeople = (signal?: AbortSignal) =>
  request<Person[]>('/api/admin/people', { signal })

export const addPerson = (email: string) =>
  request<Person[]>('/api/admin/people', { method: 'POST', body: { email } })

export const removePerson = (email: string) =>
  request<Person[]>(`/api/admin/people/${encodeURIComponent(email)}`, { method: 'DELETE' })

export type SpaceLimits = { chat_mb: number; person_mb: number; everybody_mb: number }

type Amount = { used: number; total: number }

export type ServerReport = {
  version: string
  memory: Amount
  disk: Amount
  parts: { name: keyof typeof STRINGS.administration.server.parts; bytes: number }[]
  last_backup_at: number | null
  limits: SpaceLimits
  people: { email: string; bytes: number }[]
}

export const readServer = (signal?: AbortSignal) =>
  request<ServerReport>('/api/admin/server', { signal })

export const changeLimits = (limits: SpaceLimits) =>
  request<ServerReport>('/api/admin/server/limits', { method: 'PUT', body: limits })
