import { STRINGS } from '../../strings'
import type { Harness, HarnessInput } from '../api'

const TEXT = STRINGS.harnesses.form

const DOUBLE_QUOTED = /"((?:\\["\\]|[^"\\]|\\(?!["\\]))*)"?/.source
const SINGLE_QUOTED = /'([^']*)'?/.source
const ESCAPED = /\\([ \t"'])/.source
const QUOTING = new RegExp(`${ESCAPED}|${DOUBLE_QUOTED}|${SINGLE_QUOTED}`, 'g')
const TOKEN = new RegExp(`(?:${QUOTING.source}|[^\\s"'])+`, 'g')

const unquoted = (token: string): string =>
  token.replace(
    QUOTING,
    (_, escaped?: string, double?: string, single?: string) =>
      escaped ?? double?.replace(/\\(["\\])/g, '$1') ?? single ?? '',
  )

const splitCommandLine = (text: string): string[] => (text.match(TOKEN) ?? []).map(unquoted)

const quoted = (token: string): string =>
  token === '' || /[\s"']|\\$/.test(token)
    ? `"${token.replace(/\\(?=[\\"]|$)/g, '\\\\').replace(/"/g, '\\"')}"`
    : token

export const formatCommandLine = (command: string, args: string[]): string =>
  (command === '' ? args : [command, ...args]).map(quoted).join(' ')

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
  const lines = text.split(/\r?\n/).filter((line) => line.trim() !== '')
  const pairs = lines.map((line) => {
    const [name = '', ...value] = line.split('=')
    return [name.trim(), value.join('=')] as const
  })
  return {
    values: Object.fromEntries(pairs),
    invalid: lines.find((line) => !/^\s*[^\s=][^=]*=/.test(line)),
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
  if (command === undefined || command === '')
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
      login: loginCommand ? { command: loginCommand, args: loginArgs } : null,
      consumer_subscription: draft.subscription,
      default_model: draft.defaultModel,
    },
  }
}
