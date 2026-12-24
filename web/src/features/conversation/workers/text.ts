import { record } from '../../../hosted/projection/activityProjection'

const MAX_WORKER_TEXT_CHARS = 4096

export function textValue(value: unknown): string {
  if (typeof value === 'string') return value
  if (Array.isArray(value)) return value.map(textValue).join('')
  const item = record(value)
  return typeof item?.text === 'string' ? item.text : ''
}

function isDisallowedControlChar(char: string): boolean {
  const code = char.codePointAt(0)
  if (code === undefined) return false
  return (code <= 0x1f && code !== 0x09 && code !== 0x0a && code !== 0x0d) || code === 0x7f
}

export function bounded(text: string): string {
  return [...text]
    .filter((char) => !isDisallowedControlChar(char))
    .slice(0, MAX_WORKER_TEXT_CHARS)
    .join('')
}

export function firstLine(text: string, length = 160): string {
  const line =
    text
      .split('\n')
      .map((part) => part.trim())
      .find((part) => part !== '') ?? ''
  return [...line].slice(0, length).join('')
}
