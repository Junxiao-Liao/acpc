import type { HarnessInput } from '../api'
import { STRINGS } from '../../strings'

export function splitCommandLine(text: string): string[] {
  const out: string[] = []
  let current = ''
  let quote: '"' | "'" | null = null
  let escaped = false
  for (const ch of text) {
    if (escaped) {
      current += ch
      escaped = false
      continue
    }
    if (ch === '\\' && quote !== "'") {
      escaped = true
      continue
    }
    if (quote !== null) {
      if (ch === quote) {
        quote = null
      } else {
        current += ch
      }
      continue
    }
    if (ch === '"' || ch === "'") {
      quote = ch
      continue
    }
    if (/\s/.test(ch)) {
      if (current.length > 0) {
        out.push(current)
        current = ''
      }
    } else {
      current += ch
    }
  }
  if (escaped) current += '\\'
  if (current.length > 0) out.push(current)
  return out
}

export function formatCommandLine(command: string, args: string[]): string {
  const quoteArg = (token: string) =>
    /[\s"'\\]/.test(token) ? `"${token.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"` : token
  return [command, ...args].filter((t) => t.length > 0).map(quoteArg).join(' ')
}

export function deriveHarnessId(commandLine: string): string {
  const tokens = splitCommandLine(commandLine)
  if (tokens.length === 0) return ''
  const first = tokens[0]
  const base = first.split(/[/\\]/).pop() ?? first
  let candidate = base.replace(/\.(exe|cmd|bat|sh)$/i, '')
  if ((candidate === 'npx' || candidate === 'uvx' || candidate === 'bunx') && tokens.length > 1) {
    const pkg = tokens.slice(1).find((t) => !t.startsWith('-'))
    if (pkg) {
      const lastSeg = pkg.split('/').pop() ?? pkg
      candidate = lastSeg.split('@')[0] || candidate
    }
  }
  return candidate
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 48)
}

export function buildHarnessFromForm(fields: {
  idOverride: string
  commandLine: string
  defaultModel: string
  envText: string
  loginText: string
  consumerSub: boolean
}): { ok: true; id: string; input: HarnessInput } | { ok: false; error: string } {
  const tokens = splitCommandLine(fields.commandLine)
  if (tokens.length === 0) {
    return { ok: false, error: STRINGS.settings.harnesses.commandRequired }
  }
  const id = fields.idOverride.trim() || deriveHarnessId(fields.commandLine)
  if (id === '') {
    return { ok: false, error: STRINGS.errors.local.deriveHarnessId }
  }
  const env: Record<string, string> = {}
  const entries = fields.envText
    .split(/[\n,]/)
    .map((entry) => entry.trim())
    .filter(Boolean)
  for (const pair of entries) {
    const eq = pair.indexOf('=')
    if (eq <= 0) {
      return { ok: false, error: STRINGS.settings.harnesses.invalidEnvEntry(pair) }
    }
    env[pair.slice(0, eq).trim()] = pair.slice(eq + 1).trim()
  }
  const loginTokens = splitCommandLine(fields.loginText)
  const login =
    loginTokens.length > 0 ? { command: loginTokens[0], args: loginTokens.slice(1) } : null
  const model = fields.defaultModel.trim()
  return {
    ok: true,
    id,
    input: {
      command: tokens[0],
      args: tokens.slice(1),
      env,
      login,
      consumer_subscription: fields.consumerSub,
      default_model: model === '' ? null : model,
    },
  }
}
