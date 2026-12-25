import { STRINGS } from '../../../strings'

export function LineCounts({ added, removed }: { added: number; removed: number }) {
  if (added + removed === 0) return null
  return (
    <span className="shrink-0 tabular-nums">
      <span className="sr-only">{STRINGS.steps.lineCount(added, removed)}</span>
      <span aria-hidden="true" className="flex gap-1.5">
        {added > 0 && <span className="text-success">{STRINGS.steps.added(added)}</span>}
        {removed > 0 && <span className="text-danger">{STRINGS.steps.removed(removed)}</span>}
      </span>
    </span>
  )
}
