import { request } from '../catalog/api'

export type Person = { email: string; admin: boolean; added_at?: number }

export const listPeople = (signal?: AbortSignal) =>
  request<Person[]>('/api/admin/people', { signal })

export const addPerson = (email: string) =>
  request<Person[]>('/api/admin/people', { method: 'POST', body: { email } })

export const removePerson = (email: string) =>
  request<Person[]>(`/api/admin/people/${encodeURIComponent(email)}`, { method: 'DELETE' })
