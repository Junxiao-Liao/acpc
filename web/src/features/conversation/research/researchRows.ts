import type { Row } from '../timeline/rows'
import type { Research } from './researchTypes'

export function researchIn(rows: readonly Row[], turnId: string | undefined): Research | undefined {
  const row = rows.find((item) => item.kind === 'research' && item.research.turnId === turnId)
  return row?.kind === 'research' ? row.research : undefined
}

export const isResearching = (rows: readonly Row[]): boolean =>
  rows.some((row) => row.kind === 'research' && row.research.end === undefined)
