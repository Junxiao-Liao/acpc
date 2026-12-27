import { request } from '../catalog/api'

export type ModelScope = 'mine' | 'everybody'

export type KeyProvider = {
  id: string
  name: string
  key_page: string | null
  has_key: boolean
  is_shared: boolean
}

export type ServerHarness = {
  id: string
  name: string
  providers: string[]
  is_on: boolean
  memory_mb: number
  fits: boolean
  version: string | null
  newest_version: string | null
  work: 'waiting' | 'downloading' | 'reading_models' | null
  failure: string | null
  rules: string[]
  models: { id: string; is_offered: boolean }[]
}

export type ModelSettings = { providers: KeyProvider[]; harnesses: ServerHarness[] }

const ADDRESSES: Record<ModelScope, string> = {
  mine: '/api/my-harnesses',
  everybody: '/api/admin/harnesses',
}

export function modelSettingsApi(scope: ModelScope) {
  const address = ADDRESSES[scope]
  const change = (path: string, method: 'PUT' | 'POST' | 'DELETE', body?: unknown) =>
    request<ModelSettings>(`${address}/${path}`, { method, body })
  return {
    read: (signal?: AbortSignal) => request<ModelSettings>(address, { signal }),
    saveKey: (provider: string, key: string) => change(`keys/${provider}`, 'PUT', { key }),
    removeKey: (provider: string) => change(`keys/${provider}`, 'DELETE'),
    saveRules: (harness: string, rules: string[]) => change(`${harness}/rules`, 'PUT', { rules }),
    turn: (harness: string, on: boolean) => change(`${harness}/switch`, 'PUT', { is_on: on }),
    update: (harness: string) => change(`${harness}/update`, 'POST'),
  }
}
