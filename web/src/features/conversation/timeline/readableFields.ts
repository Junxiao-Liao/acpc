import { record, TEXT_FIELDS } from './values'

const shown = (value: unknown): string =>
  typeof value === 'string' ? value : JSON.stringify(value, null, 2)

const inline = (text: string): string => (text.includes('\n') ? `\n${text}` : ` ${text}`)

export function readableFields(value: unknown): string {
  if (value === undefined || value === null) return ''
  const fields = record(value)
  if (fields === null) return shown(value)
  return Object.entries(fields)
    .filter(([, field]) => field !== undefined && field !== null && field !== '')
    .map(([name, field]) => `${name}:${inline(shown(field))}`)
    .join('\n')
}

const isPlain = (value: unknown): boolean => ['string', 'number', 'boolean'].includes(typeof value)

const plainField = ([name, value]: [string, unknown]): [string, unknown][] => {
  if (isPlain(value)) return [[name, value]]
  return Array.isArray(value) && value.length > 0 && value.every(isPlain)
    ? [[name, value.join(', ')]]
    : []
}

export function plainFields(value: unknown): string {
  const fields = record(value)
  if (fields === null) return isPlain(value) ? String(value) : ''
  const emptyResult = TEXT_FIELDS.some((name) => fields[name] === '')
  return emptyResult
    ? ''
    : readableFields(Object.fromEntries(Object.entries(fields).flatMap(plainField)))
}
