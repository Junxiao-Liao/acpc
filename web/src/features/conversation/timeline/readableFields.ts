import { record } from './values'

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
