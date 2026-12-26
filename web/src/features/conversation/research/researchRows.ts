import type { Row } from '../timeline/rows'
import type { Research, ResearchStep } from './researchTypes'

export function researchIn(rows: readonly Row[], turnId: string | undefined): Research | undefined {
  const row = rows.find((item) => item.kind === 'research' && item.research.turnId === turnId)
  return row?.kind === 'research' ? row.research : undefined
}

const TAKES_TEXT: readonly ResearchStep[] = ['research', 'write']

export const researchRuns = (rows: readonly Row[]): boolean =>
  rows.some((row) => row.kind === 'research' && row.research.end === undefined)

export const researchTakesText = (rows: readonly Row[]): boolean =>
  rows.some(
    (row) =>
      row.kind === 'research' &&
      row.research.end === undefined &&
      TAKES_TEXT.includes(row.research.step),
  )
