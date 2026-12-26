import { STRINGS } from '../../../strings'
import type { DiffLine, FileDiff } from '../../conversation/changes/lineDiff'
import type { ContentOf, LimitedText } from './approvalContent'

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

function changedLines({ text, omitted, end }: LimitedText): DiffLine[] {
  const start = text.split('\n')
  const firstOfEnd = start.length + 1
  const note = STRINGS.chat.permission.omittedCharacters(omitted)
  return [
    ...start.map(changedLine),
    ...(omitted > 0 ? [{ kind: 'gap', note } as const] : []),
    ...(end === '' ? [] : end.split('\n')).map((line, index) =>
      changedLine(line, firstOfEnd + index),
    ),
  ]
}

export function changeDiff({ path, diff }: ContentOf<'change'>): FileDiff {
  const lines = changedLines(diff)
  return {
    path,
    created: false,
    added: lines.filter(({ kind }) => kind === 'added').length,
    removed: lines.filter(({ kind }) => kind === 'removed').length,
    lines,
    numbered: false,
  }
}
