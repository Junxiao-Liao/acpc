import type { Row } from './rows'

export const sameRows = (before: readonly Row[], after: readonly Row[]): boolean =>
  before.length === after.length && before.every((row, index) => row === after[index])
