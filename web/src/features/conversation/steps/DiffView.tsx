import { memo, useMemo } from 'react'

import { classNames } from '../../../interface/classNames'
import { ScrollArea } from '../../../interface/layout/ScrollArea'
import { STRINGS } from '../../../strings'
import type { FileChange } from '../changes/fileChanges'
import { type DiffLine, type FileDiff, fileDiff } from '../changes/lineDiff'
import { CODE_BLOCK } from './blockStyles'
import { shortPath } from './callDetails'
import { LineCounts } from './LineCounts'

const ROW = {
  same: '',
  added: 'bg-success-soft',
  removed: 'bg-danger-soft',
}

const SIGN = { same: ' ', added: '+', removed: '−' }

const SIGN_COLOR = { same: '', added: 'text-success', removed: 'text-danger' }

const lineKey = (line: DiffLine, index: number): string =>
  line.kind === 'gap' ? `gap-${index}` : `${line.kind}-${line.before ?? ''}-${line.after ?? ''}`

function DiffRow({ line, numbered }: { line: DiffLine; numbered: boolean }) {
  if (line.kind === 'gap')
    return (
      <div className="border-y border-border bg-canvas px-3 py-1 text-text-tertiary select-none">
        {line.note ??
          (line.hidden === undefined ? STRINGS.steps.gap : STRINGS.steps.hiddenLines(line.hidden))}
      </div>
    )
  return (
    <div className={classNames('flex', ROW[line.kind])}>
      {numbered && (
        <span
          aria-hidden="true"
          className="w-11 shrink-0 pr-2 text-right text-text-tertiary tabular-nums select-none"
        >
          {line.after ?? line.before}
        </span>
      )}
      <span
        className={classNames(
          'shrink-0 select-none',
          numbered ? 'w-5' : 'w-8 text-center',
          SIGN_COLOR[line.kind],
        )}
      >
        {SIGN[line.kind]}
      </span>
      <span className="pr-4 whitespace-pre">{line.text === '' ? ' ' : line.text}</span>
    </div>
  )
}

export function DiffLines({
  diff,
  label,
  whole = false,
}: {
  diff: FileDiff
  label: string
  whole?: boolean
}) {
  return (
    <ScrollArea
      label={label}
      className={classNames('py-1 font-mono text-note leading-5', !whole && 'max-h-96')}
    >
      <div className="w-max min-w-full">
        {diff.lines.map((line, index) => (
          <DiffRow key={lineKey(line, index)} line={line} numbered={diff.numbered} />
        ))}
      </div>
    </ScrollArea>
  )
}

export function DiffFigure({
  diff,
  folder,
  whole = false,
}: {
  diff: FileDiff
  folder?: string
  whole?: boolean
}) {
  const path = shortPath(diff.path, folder)
  return (
    <figure className={CODE_BLOCK} data-quote-from={path}>
      <figcaption className="flex items-center gap-3 border-b border-border bg-surface-hover/60 px-3 py-2 text-note">
        <span className="min-w-0 flex-1 font-mono wrap-anywhere">{path}</span>
        <LineCounts added={diff.added} removed={diff.removed} />
      </figcaption>
      <DiffLines diff={diff} label={STRINGS.steps.changesOf(path)} whole={whole} />
    </figure>
  )
}

export const DiffView = memo(function DiffView({
  change,
  folder,
}: {
  change: FileChange
  folder?: string
}) {
  const diff = useMemo(() => fileDiff(change), [change])
  return <DiffFigure diff={diff} folder={folder} />
})
