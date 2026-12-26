import type { DiffLine, FileDiff } from '../../conversation/changes/lineDiff'
import type { ContentOf } from './approvalContent'

const LEFT_OUT = '⋮'

const FILE_HEADER = /^(?:\+\+\+|---) /

function changedLine(text: string, index: number): DiffLine {
  if (text === LEFT_OUT) return { kind: 'gap' }
  const position = { before: index, after: index }
  if (FILE_HEADER.test(text)) return { kind: 'same', text, ...position }
  if (text.startsWith('+')) return { kind: 'added', text: text.slice(1), after: index }
  if (text.startsWith('-')) return { kind: 'removed', text: text.slice(1), before: index }
  return { kind: 'same', text: text.startsWith(' ') ? text.slice(1) : text, ...position }
}

export function changeDiff({ path, diff }: ContentOf<'change'>): FileDiff {
  const lines = diff.text.split('\n').map(changedLine)
  return {
    path,
    created: false,
    added: lines.filter(({ kind }) => kind === 'added').length,
    removed: lines.filter(({ kind }) => kind === 'removed').length,
    lines,
    numbered: false,
  }
}
