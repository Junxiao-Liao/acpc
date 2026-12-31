const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

const HARNESS = /^[A-Za-z0-9._-]+$/
const LONGEST_NEW_NAME = 1000
const NOT_A_PATH_PART = /^\.{1,2}$|\p{Surrogate}/u
const PERMISSION_DECISIONS = new Set(['approve', 'deny', 'always_this_session', 'cancel'])

type LocalRequest = [method: string, path: string, body?: unknown]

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

function isNewHarnessName(value: unknown): value is string {
  if (typeof value !== 'string' || value === '' || value !== value.trim()) return false
  return value.length <= LONGEST_NEW_NAME && !NOT_A_PATH_PART.test(value)
}

function isSafeIntAtLeast(value: unknown, min: number): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min
}

const noArg =
  (request: LocalRequest): RequestBuilder =>
  (args) =>
    args.length === 0 ? request : null

const sessionAction =
  (method: string, suffix: string): RequestBuilder =>
  (args) =>
    args.length === 1 && isUuid(args[0]) ? [method, `/api/sessions/${args[0]}${suffix}`] : null

const sessionTextField =
  (suffix: string, field: string): RequestBuilder =>
  (args) =>
    args.length === 2 && isUuid(args[0]) && typeof args[1] === 'string'
      ? ['POST', `/api/sessions/${args[0]}${suffix}`, { [field]: args[1].trim() }]
      : null

function researchRequest(value: unknown): Record<string, unknown> | null {
  if (!isRecord(value) || (value.depth !== 'standard' && value.depth !== 'deep')) return null
  if (value.continues === undefined) return { depth: value.depth }
  return isUuid(value.continues) ? { depth: value.depth, continues: value.continues } : null
}

const buildPrompt: RequestBuilder = (args) => {
  const [id, text, asked] = args
  if (args.length < 2 || args.length > 3 || !isUuid(id)) return null
  if (typeof text !== 'string' || text.trim() === '') return null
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
  return ['POST', '/api/harnesses/probe', body]
}

const buildSaveTierSetup: RequestBuilder = (args) => {
  if (args.length !== 2 || !isRecord(args[0]) || typeof args[1] !== 'string') return null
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
  if (typeof query !== 'string') return null
  return ['GET', `/api/sessions/${args[0]}/files?q=${encodeURIComponent(query)}&limit=100`]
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

const boardPosts = (id: string, board: string): string =>
  `/api/sessions/${id}/boards/${encodeURIComponent(board)}/posts`

const isBoardName = (value: unknown): value is string =>
  typeof value === 'string' && value !== '' && !NOT_A_PATH_PART.test(value)

const buildReadBoard: RequestBuilder = (args) => {
  const [id, board, after] = args
  if (args.length !== 3 || !isUuid(id) || !isBoardName(board)) return null
  return isSafeIntAtLeast(after, 0) ? ['GET', `${boardPosts(id, board)}?after=${after}`] : null
}

const buildPostToBoard: RequestBuilder = (args) => {
  const [id, board, text, to] = args
  if (args.length !== 4 || !isUuid(id) || !isBoardName(board)) return null
  if (typeof text !== 'string' || text.trim() === '' || !Array.isArray(to)) return null
  return to.every((member) => typeof member === 'string')
    ? ['POST', boardPosts(id, board), { text, to }]
    : null
}

const loginAttempt =
  (method: 'GET' | 'DELETE'): RequestBuilder =>
  (args) =>
    args.length === 2 && isHarnessId(args[0]) && isUuid(args[1])
      ? [method, `/api/harnesses/${encodeURIComponent(args[0])}/login/${args[1]}`]
      : null

const REQUEST_BUILDERS: Record<string, RequestBuilder> = {
  harnesses: noArg(['GET', '/api/harnesses']),
  registryCatalog: noArg(['GET', '/api/harnesses/registry']),
  syncRegistry: noArg(['POST', '/api/harnesses/registry/sync']),
  probeHarness: buildProbeHarness,
  saveHarness: (args) =>
    args.length === 2 && isNewHarnessName(args[0]) && isRecord(args[1])
      ? ['PUT', `/api/harnesses/${encodeURIComponent(args[0])}`, args[1]]
      : null,
  renameHarness: (args) =>
    args.length === 3 && isHarnessId(args[0]) && isNewHarnessName(args[1]) && isRecord(args[2])
      ? [
          'POST',
          `/api/harnesses/${encodeURIComponent(args[0])}/rename`,
          { id: args[1], harness: args[2] },
        ]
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
  sessions: noArg(['GET', '/api/sessions']),
  skills: noArg(['GET', '/api/skills']),
  create: (args) =>
    args.length === 1 && typeof args[0] === 'string'
      ? ['POST', '/api/sessions', { harness: args[0] || null, workspace: '.' }]
      : null,
  resume: sessionAction('POST', '/resume'),
  release: sessionAction('POST', '/release'),
  boards: sessionAction('GET', '/boards'),
  readBoard: buildReadBoard,
  postToBoard: buildPostToBoard,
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
      ? ['POST', `/api/sessions/${args[0]}/switch`, { harness: args[1] }]
      : null,
  controls: sessionAction('GET', '/controls'),
  files: buildFiles,
  searchModels: (args) =>
    args.length === 2 && isUuid(args[0]) && typeof args[1] === 'string'
      ? ['GET', `/api/sessions/${args[0]}/models?q=${encodeURIComponent(args[1])}`]
      : null,
  setModel: sessionTextField('/model', 'model_id'),
  setEffort: sessionTextField('/effort', 'thought_level'),
  setMode: sessionTextField('/mode', 'mode_id'),
  startLogin: (args) =>
    args.length === 1 && isHarnessId(args[0])
      ? ['POST', `/api/harnesses/${encodeURIComponent(args[0])}/login`]
      : null,
  pollLogin: loginAttempt('GET'),
  cancelLogin: loginAttempt('DELETE'),
}

export function localRequest(action: unknown, args: unknown): LocalRequest | null {
  if (typeof action !== 'string' || !Array.isArray(args)) return null
  if (!Object.hasOwn(REQUEST_BUILDERS, action)) return null
  return REQUEST_BUILDERS[action](args)
}
