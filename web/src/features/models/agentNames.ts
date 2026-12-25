import { joinParts, STRINGS } from '../../strings'

export type Agent = {
  harness?: string | null
  model?: string | null
  givenName?: string
}

const { words, efforts, modelInHarness } = STRINGS.agents

const READABLE = /[A-Z\s]/
const RELEASE_DATE = /-20\d{6}(?=$|\[)/
const SPLIT_VERSION = /(\d)-(\d{1,2})(?![\d\p{L}.])/gu
const VERSION_AFTER_ACRONYM = /\b(GPT|GLM) (?=\d)/g

const known = (names: Readonly<Record<string, string>>, text: string): string | undefined =>
  Object.hasOwn(names, text) ? names[text] : undefined

const spelled = (word: string): string =>
  known(words, word) ?? `${word.charAt(0).toUpperCase()}${word.slice(1)}`

const readable = (id: string): string =>
  READABLE.test(id)
    ? id
    : id
        .split(/[-_[\]]+/)
        .filter((word) => word !== '')
        .map(spelled)
        .join(' ')

export const harnessName = (id: string): string => readable(id)

export const effortName = (value: string, given?: string): string =>
  known(efforts, value) ?? (given === undefined || given === value ? readable(value) : given)

export function modelName(id: string, given?: string): string {
  if (given !== undefined && given !== '' && given !== id) return given
  const parts = id.split('/').filter((part) => part !== '')
  const last = parts.at(-1) ?? id
  const effort = parts.length > 1 ? known(efforts, last) : undefined
  const model = effort === undefined ? last : (parts.at(-2) ?? last)
  const plain = readable(model.replace(RELEASE_DATE, '').replace(SPLIT_VERSION, '$1.$2')).replace(
    VERSION_AFTER_ACRONYM,
    '$1-',
  )
  return joinParts([plain, effort], ' ')
}

export const isNamed = (text: string | null | undefined): text is string =>
  typeof text === 'string' && text !== ''

export const agentName = ({ harness, model, givenName }: Agent): string | undefined =>
  isNamed(model) ? modelName(model, givenName) : isNamed(harness) ? harnessName(harness) : undefined

export function harnessBeside(agent: Agent): string | undefined {
  const { harness, model } = agent
  if (!isNamed(model) || !isNamed(harness)) return undefined
  const program = harnessName(harness)
  const nameTells = agentName(agent)?.toLowerCase().startsWith(program.toLowerCase())
  return nameTells === true ? undefined : program
}

export function agentInHarness(agent: Agent): string | undefined {
  const shown = agentName(agent)
  const program = harnessBeside(agent)
  return shown === undefined || program === undefined ? shown : modelInHarness(shown, program)
}
