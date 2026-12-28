import type { SignInStatus } from '../../features/sign-in/SignInSteps'
import { request } from '../catalog/api'

export type ModelScope = 'mine' | 'everybody'

export type KeyProvider = {
  id: string
  name: string
  key_page: string | null
  has_key: boolean
  is_shared: boolean
}

export type OwnProvider = {
  id: string
  name: string
  address: string | null
  format: string
  has_key: boolean
  is_shared: boolean
  models: number
}

export type TypedProvider = { name: string; address: string; format: string; key: string | null }

export type WebService = {
  id: string
  name: string
  key_page: string | null
  needs_key: boolean
  needs_address: boolean
  address: string | null
  is_on: boolean
}

export type HarnessSignIn = {
  id: string
  name: string
  is_signed_in: boolean
  is_shared: boolean
  takes_answer: boolean
}

export type ServerHarness = {
  id: string
  name: string
  providers: string[]
  sign_ins: HarnessSignIn[]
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

export type ModelSettings = {
  providers: KeyProvider[]
  own_providers: OwnProvider[]
  formats: string[]
  web_services: WebService[]
  harnesses: ServerHarness[]
}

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
    saveProvider: (id: string | null, provider: TypedProvider) =>
      id === null
        ? change('providers', 'POST', provider)
        : change(`providers/${id}`, 'PUT', provider),
    removeProvider: (id: string) => change(`providers/${id}`, 'DELETE'),
    saveWebService: (id: string, typed: { key?: string; address?: string }) =>
      change(`web-services/${id}`, 'PUT', typed),
    removeWebService: (id: string) => change(`web-services/${id}`, 'DELETE'),
    saveRules: (harness: string, rules: string[]) => change(`${harness}/rules`, 'PUT', { rules }),
    turn: (harness: string, on: boolean) => change(`${harness}/switch`, 'PUT', { is_on: on }),
    update: (harness: string) => change(`${harness}/update`, 'POST'),
    signOut: (harness: string, signIn: string) => change(`${harness}/sign-ins/${signIn}`, 'DELETE'),
    signIn: (harness: string, signIn: string) => {
      const place = `${address}/${harness}/sign-ins/${signIn}`
      return {
        start: () => request<SignInStatus>(`${place}/attempt`, { method: 'POST' }),
        look: (signal?: AbortSignal) => request<SignInStatus>(`${place}/attempt`, { signal }),
        answer: (text: string) =>
          request<null>(`${place}/answer`, { method: 'POST', body: { text } }),
        end: () => request<null>(`${place}/attempt`, { method: 'DELETE' }),
      }
    },
  }
}
