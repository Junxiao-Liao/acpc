const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
const PROMPT_LIMIT = 64 * 1024

const HARNESS = /^[A-Za-z0-9._-]{1,120}$/
const PROFILE = /^[A-Za-z0-9._ -]{1,64}$/
const PERMISSION_DECISIONS = new Set(['approve', 'deny', 'always_this_session', 'cancel'])

export type LocalRequest = [method: string, path: string, body?: unknown, timeoutMs?: number]

type RequestBuilder = (args: unknown[]) => LocalRequest | null

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

function isUuid(value: unknown): value is string {
  return typeof value === 'string' && UUID.test(value)
}

function isHarnessId(value: unknown): value is string {
  return typeof value === 'string' && HARNESS.test(value)
}

function isProfileName(value: unknown): value is string {
  return typeof value === 'string' && PROFILE.test(value)
}

function isSafeIntAtLeast(value: unknown, min: number): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min
}

function isTrimmedBoundedString(value: unknown, maxLength: number): value is string {
  return typeof value === 'string' && value.trim().length >= 1 && value.length <= maxLength
}

const noArg =
  (request: LocalRequest): RequestBuilder =>
  (args) =>
    args.length === 0 ? request : null

const sessionAction =
  (method: string, suffix: string, timeoutMs?: number): RequestBuilder =>
  (args) => {
    if (args.length !== 1 || !isUuid(args[0])) return null
    const url = `/api/sessions/${args[0]}${suffix}`
    return timeoutMs === undefined ? [method, url] : [method, url, undefined, timeoutMs]
  }

const sessionTextField =
  (suffix: string, field: string, maxLength: number): RequestBuilder =>
  (args) => {
    if (args.length !== 2 || !isUuid(args[0]) || !isTrimmedBoundedString(args[1], maxLength))
      return null
    return ['POST', `/api/sessions/${args[0]}${suffix}`, { [field]: args[1].trim() }]
  }

function researchRequest(value: unknown): Record<string, unknown> | null {
  if (!isRecord(value) || (value.depth !== 'standard' && value.depth !== 'deep')) return null
  if (value.continues === undefined) return { depth: value.depth }
  return isUuid(value.continues) ? { depth: value.depth, continues: value.continues } : null
}

const buildPrompt: RequestBuilder = (args) => {
  const [id, text, asked] = args
  if (args.length < 2 || args.length > 3 || !isUuid(id)) return null
  if (!isTrimmedBoundedString(text, PROMPT_LIMIT)) return null
  const research = args.length === 3 ? researchRequest(asked) : undefined
  if (research === null) return null
  return [
    'POST',
    `/api/sessions/${id}/prompts`,
    research === undefined ? { text } : { text, research },
  ]
}

const buildProbeHarness: RequestBuilder = (args) => {
  if (args.length < 1 || args.length > 2 || !isRecord(args[0])) return null
  const body =
    args.length === 2 && isHarnessId(args[1]) ? { ...args[0], harness_id: args[1] } : args[0]
  return ['POST', '/api/harnesses/probe', body, 30_000]
}

const buildSaveTierSetup: RequestBuilder = (args) => {
  if (args.length !== 2 || !isRecord(args[0]) || !isTrimmedBoundedString(args[1], 64)) return null
  return ['PUT', '/api/tier-setup', { setup: args[0], expected_revision: args[1] }]
}

const buildHistory: RequestBuilder = (args) => {
  if (args.length < 1 || args.length > 2 || !isUuid(args[0])) return null
  if (args.length === 2 && !isSafeIntAtLeast(args[1], 1)) return null
  const query = args.length === 2 ? `?before=${args[1]}` : ''
  return ['GET', `/api/sessions/${args[0]}/history${query}`]
}

const buildFiles: RequestBuilder = (args) => {
  if (args.length < 1 || args.length > 2 || !isUuid(args[0])) return null
  const query = args.length === 2 ? args[1] : ''
  if (typeof query !== 'string' || query.length > 240) return null
  return ['GET', `/api/sessions/${args[0]}/files?q=${encodeURIComponent(query)}&limit=30`]
}

const buildResolvePermission: RequestBuilder = (args) => {
  if (args.length !== 3 || !isUuid(args[0]) || !isUuid(args[1])) return null
  if (typeof args[2] !== 'string' || !PERMISSION_DECISIONS.has(args[2])) return null
  return ['POST', `/api/sessions/${args[0]}/permissions/${args[1]}`, { decision: args[2] }]
}

const buildResolveForm: RequestBuilder = (args) => {
  if (args.length !== 3 || !isUuid(args[0]) || !isUuid(args[1]) || !isRecord(args[2])) return null
  return ['POST', `/api/sessions/${args[0]}/forms/${args[1]}`, args[2]]
}

const REQUEST_BUILDERS: Record<string, RequestBuilder> = {
  harnesses: noArg(['GET', '/api/harnesses']),
  registryCatalog: noArg(['GET', '/api/harnesses/registry']),
  syncRegistry: noArg(['POST', '/api/harnesses/registry/sync', undefined, 30_000]),
  probeHarness: buildProbeHarness,
  saveHarness: (args) =>
    args.length === 2 && isHarnessId(args[0]) && isRecord(args[1])
      ? ['PUT', `/api/harnesses/${encodeURIComponent(args[0])}`, args[1]]
      : null,
  deleteHarness: (args) =>
    args.length === 1 && isHarnessId(args[0])
      ? ['DELETE', `/api/harnesses/${encodeURIComponent(args[0])}`]
      : null,
  settings: noArg(['GET', '/api/settings']),
  saveSettings: (args) =>
    args.length === 1 && isRecord(args[0]) ? ['PUT', '/api/settings', args[0]] : null,
  tierSetup: noArg(['GET', '/api/tier-setup']),
  saveTierSetup: buildSaveTierSetup,
  profiles: noArg(['GET', '/api/profiles']),
  saveProfile: (args) =>
    args.length === 2 && isProfileName(args[0]) && isRecord(args[1])
      ? ['PUT', `/api/profiles/${encodeURIComponent(args[0])}`, args[1]]
      : null,
  deleteProfile: (args) =>
    args.length === 1 && isProfileName(args[0])
      ? ['DELETE', `/api/profiles/${encodeURIComponent(args[0])}`]
      : null,
  sessions: noArg(['GET', '/api/sessions']),
  skills: noArg(['GET', '/api/skills']),
  create: (args) =>
    args.length === 1 && typeof args[0] === 'string' && args[0].length <= 256
      ? ['POST', '/api/sessions', { harness: args[0] || null, workspace: '.' }, 120_000]
      : null,
  resume: sessionAction('POST', '/resume', 120_000),
  release: sessionAction('POST', '/release'),
  history: buildHistory,
  events: (args) =>
    args.length === 2 && isUuid(args[0]) && isSafeIntAtLeast(args[1], 0)
      ? ['GET', `/api/sessions/${args[0]}/events?after_seq=${args[1]}`]
      : null,
  attention: noArg(['GET', '/api/attention']),
  form: (args) =>
    args.length === 2 && isUuid(args[0]) && isUuid(args[1])
      ? ['GET', `/api/sessions/${args[0]}/forms/${args[1]}`]
      : null,
  decisions: sessionAction('GET', '/decisions'),
  prompt: buildPrompt,
  cancelTurn: (args) =>
    args.length === 2 && isUuid(args[0]) && isUuid(args[1])
      ? ['POST', `/api/sessions/${args[0]}/turns/${args[1]}/cancel`]
      : null,
  resolvePermission: buildResolvePermission,
  resolveForm: buildResolveForm,
  switchHarness: (args) =>
    args.length === 2 && isUuid(args[0]) && isHarnessId(args[1])
      ? ['POST', `/api/sessions/${args[0]}/switch`, { harness: args[1] }, 120_000]
      : null,
  controls: sessionAction('GET', '/controls'),
  files: buildFiles,
  searchModels: (args) =>
    args.length === 2 && isUuid(args[0]) && typeof args[1] === 'string' && args[1].length <= 120
      ? ['GET', `/api/sessions/${args[0]}/models?q=${encodeURIComponent(args[1])}`]
      : null,
  setModel: sessionTextField('/model', 'model_id', 160),
  setEffort: sessionTextField('/effort', 'thought_level', 120),
  setMode: sessionTextField('/mode', 'mode_id', 120),
  startLogin: (args) =>
    args.length === 1 && isHarnessId(args[0])
      ? ['POST', `/api/harnesses/${encodeURIComponent(args[0])}/login`]
      : null,
  pollLogin: (args) =>
    args.length === 2 && isHarnessId(args[0]) && isUuid(args[1])
      ? ['GET', `/api/harnesses/${encodeURIComponent(args[0])}/login/${args[1]}`]
      : null,
}

export function localRequest(action: unknown, args: unknown): LocalRequest | null {
  if (typeof action !== 'string' || !Array.isArray(args)) return null
  if (!Object.hasOwn(REQUEST_BUILDERS, action)) return null
  return REQUEST_BUILDERS[action](args)
}
