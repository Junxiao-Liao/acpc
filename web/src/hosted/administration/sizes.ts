import { STRINGS } from '../../strings'

const TEXT = STRINGS.administration.server
export const MEGABYTE = 1024 * 1024
const GIGABYTE = 1024 * MEGABYTE

const number = (value: number, digits: number) =>
  value.toLocaleString(STRINGS.common.locale, { maximumFractionDigits: digits })

export function sizeText(bytes: number): string {
  if (bytes >= GIGABYTE) return TEXT.gigabytes(number(bytes / GIGABYTE, 1))
  return TEXT.megabytes(number(bytes / MEGABYTE, bytes < 10 * MEGABYTE ? 1 : 0))
}
