import { record } from '../../../hosted/projection/activityProjection'

const MAX_WORKER_TEXT_CHARS = 4096

export function textValue(value: unknown): string {
  if (typeof value === 'string') return value
  if (Array.isArray(value)) return value.map(textValue).join('')
  const item = record(value)
  return typeof item?.text === 'string' ? item.text : ''
}

export function bounded(text: string): string {
  return [...text.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, '')]
    .slice(0, MAX_WORKER_TEXT_CHARS)
    .join('')
}

export function firstLine(text: string, length = 160): string {
  const line = text.split('\n').map((part) => part.trim()).find((part) => part !== '') ?? ''
  return [...line].slice(0, length).join('')
}
