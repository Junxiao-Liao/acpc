import type { FileChange } from './fileChanges'
import { type Edit, lineEdits } from './lineEdits'
import { patchLines } from './patchLines'

export type DiffLine =
  | { kind: 'same' | 'added' | 'removed'; text: string; before?: number; after?: number }
  | { kind: 'gap'; hidden?: number; note?: string }

export type FileDiff = {
  path: string
  created: boolean
  added: number
  removed: number
  lines: readonly DiffLine[]
  numbered: boolean
}

const CONTEXT_LINES = 3

const linesOf = (text: string): string[] => {
  if (text === '') return []
  const lines = text.replace(/\r\n/g, '\n').split('\n')
  return lines[lines.length - 1] === '' ? lines.slice(0, -1) : lines
}

function numberedLines(edits: readonly Edit[], first: number): DiffLine[] {
  let before = first
  let after = first
  return edits.map(({ kind, text }) => {
    const line = {
      kind,
      text,
      ...(kind === 'added' ? {} : { before }),
      ...(kind === 'removed' ? {} : { after }),
    }
    if (kind !== 'added') before += 1
    if (kind !== 'removed') after += 1
    return line
  })
}

function withoutFarLines(lines: readonly DiffLine[]): DiffLine[] {
  const near = new Set<number>()
  lines.forEach((line, index) => {
    if (line.kind === 'same') return
    for (let offset = -CONTEXT_LINES; offset <= CONTEXT_LINES; offset += 1) near.add(index + offset)
  })
  const shown: DiffLine[] = []
  let hidden = 0
  const closeGap = () => {
    if (hidden > 0) shown.push({ kind: 'gap', hidden })
    hidden = 0
  }
  lines.forEach((line, index) => {
    if (!near.has(index)) {
      hidden += 1
      return
    }
    closeGap()
    shown.push(line)
  })
  closeGap()
  return shown
}

const count = (lines: readonly DiffLine[], kind: DiffLine['kind']) =>
  lines.filter((line) => line.kind === kind).length

const pathInPatch = (patch: string): string =>
  /^\+\+\+ (?:b\/)?(\S+)/m.exec(patch)?.[1] ?? /^\*\*\* \w+ File: (.+)$/m.exec(patch)?.[1] ?? ''

export function fileDiff(change: FileChange): FileDiff {
  if ('patch' in change) {
    const lines = patchLines(linesOf(change.patch))
    return {
      path: change.path === '' ? pathInPatch(change.patch) : change.path,
      created: /^--- \/dev\/null$/m.test(change.patch),
      added: count(lines, 'added'),
      removed: count(lines, 'removed'),
      lines,
      numbered: /^@@ -\d/m.test(change.patch),
    }
  }
  const created = change.before === null || change.before === ''
  const edits = lineEdits(linesOf(change.before ?? ''), linesOf(change.after))
  const lines = numberedLines(edits, change.line ?? 1)
  return {
    path: change.path,
    created,
    added: count(lines, 'added'),
    removed: count(lines, 'removed'),
    lines: withoutFarLines(lines),
    numbered:
      created || change.line !== undefined || `${change.before}${change.after}`.endsWith('\n'),
  }
}
