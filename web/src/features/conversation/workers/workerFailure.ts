import type { Row, RowOf } from '../timeline/rows'
import { callFailed, type ToolCall } from '../timeline/toolCall'

const PROGRAM = /^[\w./-]+: /

function errorLine(output: string): string | undefined {
  const lines = output.split('\n').map((line) => line.trim())
  const last = lines.findLastIndex((line) => line !== '')
  const program = PROGRAM.exec(lines[last] ?? '')?.[0]
  if (program === undefined) return lines[last]
  const before = lines.findLastIndex((line, index) => index < last && !line.startsWith(program))
  return lines[before + 1]
}

const isFailedStep = (row: Row): row is RowOf<'tool'> => row.kind === 'tool' && callFailed(row.call)

export const failedStep = (rows: readonly Row[]): ToolCall | undefined =>
  rows.findLast(isFailedStep)?.call

export const workerFailure = (
  rows: readonly Row[],
  stopReason: string | undefined,
): string | undefined =>
  stopReason === undefined || stopReason === 'error'
    ? errorLine(failedStep(rows)?.output ?? '')
    : stopReason
