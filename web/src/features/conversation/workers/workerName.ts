import { STRINGS } from '../../../strings'

const TEXT = STRINGS.chat.workers
const NUMBERED = /^worker-(\d+)$/

export function workerName(name: string): string {
  const number = NUMBERED.exec(name)?.[1]
  return number === undefined ? name : TEXT.numbered(number)
}

export function askerName(origin: string): string {
  const name = origin.split(TEXT.permissionOriginSuffix('')).at(-1) ?? ''
  return NUMBERED.test(name) ? workerName(name) : origin
}
