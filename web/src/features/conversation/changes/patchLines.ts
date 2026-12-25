import type { DiffLine } from './lineDiff'
import type { Edit } from './lineEdits'

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/

const HEADER = /^(?:diff |index |--- |\+\+\+ |\*\*\* |new file |deleted file |\\ )/

type Position = { before: number; after: number; oldLeft: number; newLeft: number }

const START: Position = { before: 1, after: 1, oldLeft: 0, newLeft: 0 }

const startOf = (hunk: RegExpExecArray): Position => ({
  before: Number(hunk[1]),
  after: Number(hunk[3]),
  oldLeft: Number(hunk[2] ?? 1),
  newLeft: Number(hunk[4] ?? 1),
})

const kindOf = (text: string): Edit['kind'] =>
  text.startsWith('+') ? 'added' : text.startsWith('-') ? 'removed' : 'same'

function positionAfter(at: Position, kind: Edit['kind']): Position {
  const inOld = kind === 'added' ? 0 : 1
  const inNew = kind === 'removed' ? 0 : 1
  return {
    before: at.before + inOld,
    after: at.after + inNew,
    oldLeft: at.oldLeft - inOld,
    newLeft: at.newLeft - inNew,
  }
}

const lineAt = (at: Position, kind: Edit['kind'], text: string): DiffLine => ({
  kind,
  text: text.slice(1),
  ...(kind === 'added' ? {} : { before: at.before }),
  ...(kind === 'removed' ? {} : { after: at.after }),
})

const isBetweenHunks = (at: Position): boolean => at.oldLeft <= 0 && at.newLeft <= 0

export function patchLines(patch: readonly string[]): DiffLine[] {
  const lines: DiffLine[] = []
  let at = START
  for (const text of patch) {
    const between = isBetweenHunks(at)
    if (between && text.startsWith('@@')) {
      const hunk = HUNK.exec(text)
      if (lines.length > 0) lines.push({ kind: 'gap' })
      if (hunk !== null) at = startOf(hunk)
      continue
    }
    if (between && HEADER.test(text)) continue
    const kind = kindOf(text)
    lines.push(lineAt(at, kind, text))
    at = positionAfter(at, kind)
  }
  return lines
}
