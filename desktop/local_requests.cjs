const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

function localRequest(action, args) {
  if (!Array.isArray(args)) return null
  switch (action) {
    case 'harnesses':
      return args.length === 0 ? ['GET', '/api/harnesses'] : null
    case 'sessions':
      return args.length === 0 ? ['GET', '/api/sessions'] : null
    case 'create': {
      if (args.length !== 1 || typeof args[0] !== 'string' || args[0].length < 1 || args[0].length > 256) return null
      return ['POST', '/api/sessions', { harness: args[0], workspace: '.' }]
    }
    case 'resume':
      if (args.length !== 1 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      return ['POST', `/api/sessions/${args[0]}/resume`]
    case 'release':
      if (args.length !== 1 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      return ['DELETE', `/api/sessions/${args[0]}`]
    case 'events': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      const after = args[1]
      if (typeof after !== 'number' || !Number.isSafeInteger(after) || after < 0) return null
      return ['GET', `/api/sessions/${args[0]}/events?after_seq=${after}`]
    }
    case 'prompt': {
      if (args.length !== 2 || typeof args[0] !== 'string' || !UUID.test(args[0])) return null
      const text = args[1]
      if (typeof text !== 'string' || text.length < 1 || text.length > 3000 || text.trim().length === 0) return null
      return ['POST', `/api/sessions/${args[0]}/prompts`, { text }]
    }
    default:
      return null
  }
}

module.exports = { localRequest }
