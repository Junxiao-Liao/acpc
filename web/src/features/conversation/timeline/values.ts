export type Fields = Record<string, unknown>

export function record(input: unknown): Fields | null {
  return typeof input === 'object' && input !== null && !Array.isArray(input)
    ? (input as Fields)
    : null
}

export function identifier(value: unknown): string | null {
  return typeof value === 'string' && value !== '' ? value : null
}

export function firstText(...values: readonly unknown[]): string | undefined {
  return values.find((value): value is string => typeof value === 'string' && value.trim() !== '')
}

export function firstNumber(...values: readonly unknown[]): number | undefined {
  return values.find((value): value is number => typeof value === 'number')
}

export function textBlock(value: unknown): string | null {
  const block = record(value)
  return block?.type === 'text' && typeof block.text === 'string' ? block.text : null
}

const joined = (pieces: readonly (string | null)[]): string | null => {
  const known = pieces.filter((piece): piece is string => piece !== null && piece !== '')
  return known.length === 0 ? null : [...new Set(known)].join('\n')
}

export const TEXT_FIELDS = [
  'stdout',
  'stderr',
  'error',
  'message',
  'content',
  'result',
  'output',
  'resource',
  'data',
]

export function textInside(value: unknown): string | null {
  if (typeof value === 'string') return value
  if (typeof value === 'number' || typeof value === 'boolean') return String(value)
  if (Array.isArray(value)) return joined(value.map(textInside))
  const fields = record(value)
  if (fields === null || fields.type === 'image') return null
  if (typeof fields.text === 'string') return fields.text
  if (typeof fields.output === 'string' && fields.output !== '') return fields.output
  return joined(TEXT_FIELDS.map((key) => textInside(fields[key])))
}
