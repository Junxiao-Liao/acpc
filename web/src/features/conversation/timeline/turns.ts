import type { Row, RowOf } from './rows'

export type StepRow = RowOf<'tool'> | RowOf<'thought'> | RowOf<'decision'>

export type Block =
  | { kind: 'steps'; key: string; rows: readonly StepRow[] }
  | { kind: 'workers'; key: string; rows: readonly RowOf<'worker'>[] }
  | { kind: 'row'; key: string; row: Exclude<Row, StepRow | RowOf<'worker'>> }

export type Turn = { key: string; rows: readonly Row[] }

export function turnsOf(rows: readonly Row[]): Turn[] {
  const turns: { key: string; rows: Row[] }[] = []
  for (const row of rows) {
    const current = turns[turns.length - 1]
    if (current === undefined || row.kind === 'prompt') turns.push({ key: row.key, rows: [row] })
    else current.rows.push(row)
  }
  return turns
}

const isStep = (row: Row): row is StepRow =>
  row.kind === 'tool' || row.kind === 'thought' || row.kind === 'decision'

const isEmpty = (row: Row): boolean =>
  (row.kind === 'message' || row.kind === 'thought') && row.text.trim() === ''

function blockFor(row: Row): Block {
  if (isStep(row)) return { kind: 'steps', key: row.key, rows: [row] }
  if (row.kind === 'worker') return { kind: 'workers', key: row.key, rows: [row] }
  return { kind: 'row', key: row.key, row }
}

export function blocksOf(rows: readonly Row[]): Block[] {
  const blocks: Block[] = []
  for (const row of rows) {
    if (isEmpty(row)) continue
    const previous = blocks[blocks.length - 1]
    if (previous?.kind === 'steps' && isStep(row))
      blocks[blocks.length - 1] = { ...previous, rows: [...previous.rows, row] }
    else if (previous?.kind === 'workers' && row.kind === 'worker')
      blocks[blocks.length - 1] = { ...previous, rows: [...previous.rows, row] }
    else blocks.push(blockFor(row))
  }
  return blocks
}
