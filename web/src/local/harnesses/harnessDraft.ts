import { STRINGS } from '../../strings'
import type { Harness, HarnessInput } from '../api'

const TEXT = STRINGS.harnesses.form

type SplitState = {
  out: string[]
  current: string
  quote: '"' | "'" | null
  escaped: boolean
}

function advanceSplitState(state: SplitState, ch: string) {
  if (state.escaped) {
    state.current += ch
    state.escaped = false
    return
  }
  if (ch === '\\' && state.quote !== "'") {
    state.escaped = true
    return
  }
  if (state.quote !== null) {
    if (ch === state.quote) state.quote = null
    else state.current += ch
    return
  }
  if (ch === '"' || ch === "'") {
    state.quote = ch
    return
  }
  if (!/\s/.test(ch)) {
    state.current += ch
    return
  }
  if (state.current.length > 0) {
    state.out.push(state.current)
    state.current = ''
  }
}

function splitCommandLine(text: string): string[] {
  const state: SplitState = { out: [], current: '', quote: null, escaped: false }
  for (const ch of text) advanceSplitState(state, ch)
  if (state.escaped) state.current += '\\'
  if (state.current.length > 0) state.out.push(state.current)
  return state.out
}

export function formatCommandLine(command: string, args: string[]): string {
  const quoteArg = (token: string) =>
    /[\s"'\\]/.test(token) ? `"${token.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"` : token
  return [command, ...args]
    .filter((t) => t.length > 0)
    .map(quoteArg)
    .join(' ')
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

export type HarnessDraft = {
  name: string
  commandLine: string
  environment: string
  loginLine: string
  subscription: boolean
  defaultModel: string | null
}

export const EMPTY_DRAFT: HarnessDraft = {
  name: '',
  commandLine: '',
  environment: '',
  loginLine: '',
  subscription: false,
  defaultModel: null,
}

export function draftOfHarness(harness: Harness): HarnessDraft {
  return {
    name: harness.id,
    commandLine: formatCommandLine(harness.command, harness.args),
    environment: Object.entries(harness.env)
      .map(([name, value]) => `${name}=${value}`)
      .join('\n'),
    loginLine:
      harness.login === null ? '' : formatCommandLine(harness.login.command, harness.login.args),
    subscription: harness.consumer_subscription,
    defaultModel: harness.default_model,
  }
}

const nameOfDraft = (draft: HarnessDraft): string =>
  draft.name.trim() || deriveHarnessId(draft.commandLine)

export const hasMoreOptions = (draft: HarnessDraft): boolean =>
  draft.environment !== '' || draft.loginLine !== '' || draft.subscription

type Environment = { values: Record<string, string>; invalid?: string }

function environmentOf(text: string): Environment {
  const entries = text
    .split(/[\n,]/)
    .map((entry) => entry.trim())
    .filter(Boolean)
  const pairs = entries.map((entry) => {
    const [name = '', ...value] = entry.split('=')
    return [name.trim(), value.join('=').trim()] as const
  })
  return {
    values: Object.fromEntries(pairs),
    invalid: entries.find((entry) => entry.indexOf('=') <= 0),
  }
}

export type DraftField = 'name' | 'commandLine' | 'environment'

export function harnessOfDraft(
  draft: HarnessDraft,
):
  | { ok: true; id: string; input: HarnessInput }
  | { ok: false; field: DraftField; problem: string } {
  const [command, ...args] = splitCommandLine(draft.commandLine)
  const id = nameOfDraft(draft)
  const environment = environmentOf(draft.environment)
  const [loginCommand, ...loginArgs] = splitCommandLine(draft.loginLine)
  if (command === undefined)
    return { ok: false, field: 'commandLine', problem: TEXT.commandMissing }
  if (id === '') return { ok: false, field: 'name', problem: TEXT.nameMissing }
  if (environment.invalid !== undefined)
    return {
      ok: false,
      field: 'environment',
      problem: TEXT.invalidEnvironment(environment.invalid),
    }
  return {
    ok: true,
    id,
    input: {
      command,
      args,
      env: environment.values,
      login: loginCommand === undefined ? null : { command: loginCommand, args: loginArgs },
      consumer_subscription: draft.subscription,
      default_model: draft.defaultModel,
    },
  }
}
