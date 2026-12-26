import { STRINGS } from '../strings'

const REGISTRATION_BYTES = 512 * 1024
const SHORTEST_TEXT = 64
const HALF_A_CHARACTER_AT_THE_END = /[\uD800-\uDBFF]$/

type Message = { type: string; [field: string]: unknown }

const fits = (text: string, mostBytes: number): boolean => Buffer.byteLength(text) <= mostBytes

function withShorterTexts(value: unknown, longest: number): unknown {
  if (typeof value === 'string') {
    if (value.length <= longest) return value
    const start = value.slice(0, longest).replace(HALF_A_CHARACTER_AT_THE_END, '')
    return `${start}\n${STRINGS.bridge.restLeftOut}`
  }
  if (Array.isArray(value)) return value.map((item) => withShorterTexts(item, longest))
  if (value === null || typeof value !== 'object') return value
  return Object.fromEntries(
    Object.entries(value).map(([name, item]) => [name, withShorterTexts(item, longest)]),
  )
}

export function encodeWithin(mostBytes: number, message: Message): string | null {
  const whole = JSON.stringify(message)
  if (fits(whole, mostBytes)) return whole
  for (let longest = mostBytes / 2; longest >= SHORTEST_TEXT; longest /= 2) {
    const shorter = JSON.stringify(withShorterTexts(message, longest))
    if (fits(shorter, mostBytes)) return shorter
  }
  return null
}

export function encodeRegistration(registration: Message): {
  text: string
  controlsFollow: boolean
} {
  const whole = JSON.stringify(registration)
  if (fits(whole, REGISTRATION_BYTES)) return { text: whole, controlsFollow: false }
  const controls = { models: [], commands: [] }
  return { text: JSON.stringify({ ...registration, controls }), controlsFollow: true }
}

export const mostBytesOf = (stated: unknown): number =>
  typeof stated === 'number' && Number.isSafeInteger(stated) && stated > 0
    ? stated
    : REGISTRATION_BYTES
