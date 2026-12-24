const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
const HARNESS = /^[A-Za-z0-9._-]{1,120}$/
const PROFILE = /^[A-Za-z0-9._ -]{1,64}$/
const PERMISSION_DECISIONS = new Set(['approve', 'deny', 'always_this_session', 'cancel'])

export type LocalRequest = [method: string, path: string, body?: unknown, timeoutMs?: number]

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null ? value as Record<string, unknown> : null
}

export function localRequest(action: unknown, args: unknown): LocalRequest | null {
  if (!Array.isArray(args)) return null
  switch (action) {
    case 'harnesses':
      return args.length === 0 ? ['GET', '/api/harnesses'] : null
    case 'registryCatalog':
      return args.length === 0 ? ['GET', '/api/harnesses/registry'] : null
    case 'syncRegistry':
      return args.length === 0 ? ['POST', '/api/harnesses/registry/sync', undefined, 30_000] : null
    case 'probeHarness': {
      if (args.length < 1 || args.length > 2 || typeof args[0] !== 'object' || args[0] === null) return null
      const body = args.length === 2 && typeof args[1] === 'string' && HARNESS.test(args[1])
        ? { ...(args[0] as Record<string, unknown>), harness_id: args[1] }
        : args[0]
      return ['POST', '/api/harnesses/probe', body, 30_000]
    }
    case 'saveHarness': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !HARNESS.test(args[0])) return null
      if (typeof args[1] !== 'object' || args[1] === null) return null
      return ['PUT', `/api/harnesses/${encodeURIComponent(args[0])}`, args[1]]
    }
    case 'deleteHarness': {
      if (args.length !== 1 || typeof args[0] !== 'string' || !HARNESS.test(args[0])) return null
      return ['DELETE', `/api/harnesses/${encodeURIComponent(args[0])}`]
    }
    case 'settings':
      return args.length === 0 ? ['GET', '/api/settings'] : null
    case 'saveSettings': {
      if (args.length !== 1 || typeof args[0] !== 'object' || args[0] === null) return null
      return ['PUT', '/api/settings', args[0]]
    }
    case 'tierTargets':
      return args.length === 0 ? ['GET', '/api/tier-targets'] : null
    case 'setTierPreferences': {
      if (args.length !== 1) return null
      const body = record(args[0])
      if (body === null) return null
      if (typeof body.tier !== 'string' || !/^(lead|middle|worker)$/.test(body.tier)) return null
      if (typeof body.harness_id !== 'string' || !HARNESS.test(body.harness_id)) return null
      if (body.expected_revision !== undefined && (typeof body.expected_revision !== 'number' || !Number.isSafeInteger(body.expected_revision) || body.expected_revision < 0)) return null
      if (body.model_id !== undefined && typeof body.model_id !== 'string') return null
      if (body.thought_level !== undefined && typeof body.thought_level !== 'string') return null
      return ['POST', '/api/tier-preferences', {
        tier: body.tier,
        harness_id: body.harness_id,
        expected_revision: body.expected_revision,
        model_id: body.model_id,
        thought_level: body.thought_level,
      }]
    }
    case 'profiles':
      return args.length === 0 ? ['GET', '/api/profiles'] : null
    case 'saveProfile': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !PROFILE.test(args[0])) return null
      if (typeof args[1] !== 'object' || args[1] === null) return null
      return ['PUT', `/api/profiles/${encodeURIComponent(args[0])}`, args[1]]
    }
    case 'deleteProfile': {
      if (args.length !== 1 || typeof args[0] !== 'string' || !PROFILE.test(args[0])) return null
      return ['DELETE', `/api/profiles/${encodeURIComponent(args[0])}`]
    }
    case 'sessions':
      return args.length === 0 ? ['GET', '/api/sessions'] : null
    case 'skills':
      return args.length === 0 ? ['GET', '/api/skills'] : null
    case 'create': {
      if (args.length !== 1 || typeof args[0] !== 'string' || args[0].length > 256) return null
      return ['POST', '/api/sessions', { harness: args[0] || null, workspace: '.' }, 120_000]
    }
    case 'resume':
      if (args.length !== 1 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      return ['POST', `/api/sessions/${args[0]}/resume`, undefined, 120_000]
    case 'release':
      if (args.length !== 1 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      return ['DELETE', `/api/sessions/${args[0]}`]
    case 'history': {
      if (args.length < 1 || args.length > 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (args.length === 2) {
        const before = args[1]
        if (typeof before !== 'number' || !Number.isSafeInteger(before) || before < 1) return null
        return ['GET', `/api/sessions/${args[0]}/history?before=${before}`]
      }
      return ['GET', `/api/sessions/${args[0]}/history`]
    }
    case 'events': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      const after = args[1]
      if (typeof after !== 'number' || !Number.isSafeInteger(after) || after < 0) return null
      return ['GET', `/api/sessions/${args[0]}/events?after_seq=${after}`]
    }
    case 'attention':
      return args.length === 0 ? ['GET', '/api/attention'] : null
    case 'form': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || !UUID.test(args[1])) return null
      return ['GET', `/api/sessions/${args[0]}/forms/${args[1]}`]
    }
    case 'decisions': {
      if (args.length !== 1 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      return ['GET', `/api/sessions/${args[0]}/decisions`]
    }
    case 'prompt': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      const text = args[1]
      if (typeof text !== 'string' || text.length < 1 || text.length > 3000 || text.trim().length === 0) return null
      return ['POST', `/api/sessions/${args[0]}/prompts`, { text }]
    }
    case 'cancelTurn': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || !UUID.test(args[1])) return null
      return ['POST', `/api/sessions/${args[0]}/turns/${args[1]}/cancel`]
    }
    case 'resolvePermission': {
      if (args.length !== 3 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || !UUID.test(args[1])) return null
      if (typeof args[2] !== 'string' || !PERMISSION_DECISIONS.has(args[2])) return null
      return ['POST', `/api/sessions/${args[0]}/permissions/${args[1]}`, { decision: args[2] }]
    }
    case 'resolveForm': {
      if (args.length !== 3 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || !UUID.test(args[1])) return null
      if (typeof args[2] !== 'object' || args[2] === null) return null
      return ['POST', `/api/sessions/${args[0]}/forms/${args[1]}`, args[2]]
    }
    case 'switchHarness': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || !HARNESS.test(args[1])) return null
      return ['POST', `/api/sessions/${args[0]}/switch`, { harness: args[1] }, 120_000]
    }
    case 'controls': {
      if (args.length !== 1 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      return ['GET', `/api/sessions/${args[0]}/controls`]
    }
    case 'files': {
      if (args.length < 1 || args.length > 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      const query = args.length === 2 ? args[1] : ''
      if (typeof query !== 'string' || query.length > 240) return null
      return ['GET', `/api/sessions/${args[0]}/files?q=${encodeURIComponent(query)}&limit=30`]
    }
    case 'searchModels': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || args[1].length > 120) return null
      return ['GET', `/api/sessions/${args[0]}/models?q=${encodeURIComponent(args[1])}`]
    }
    case 'setModel': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || args[1].trim().length < 1 || args[1].length > 160) return null
      return ['POST', `/api/sessions/${args[0]}/model`, { model_id: args[1].trim() }]
    }
    case 'setEffort': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || args[1].trim().length < 1 || args[1].length > 120) return null
      return ['POST', `/api/sessions/${args[0]}/effort`, { thought_level: args[1].trim() }]
    }
    case 'setMode': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      if (typeof args[1] !== 'string' || args[1].trim().length < 1 || args[1].length > 120) return null
      return ['POST', `/api/sessions/${args[0]}/mode`, { mode_id: args[1].trim() }]
    }
    case 'startLogin': {
      if (args.length !== 1 || typeof args[0] !== 'string' || !HARNESS.test(args[0])) return null
      return ['POST', `/api/harnesses/${encodeURIComponent(args[0])}/login`]
    }
    case 'pollLogin': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !HARNESS.test(args[0])) return null
      if (typeof args[1] !== 'string' || !UUID.test(args[1])) return null
      return ['GET', `/api/harnesses/${encodeURIComponent(args[0])}/login/${args[1]}`]
    }
    default:
      return null
  }
}
