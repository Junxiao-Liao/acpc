import { Circle, CircleCheck, CircleDot, type LucideIcon } from 'lucide-react'
import { memo } from 'react'

import { classNames } from '../../../interface/classNames'
import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import { Markdown } from '../markdown/Markdown'
import type { PlanEntry, RowOf } from '../timeline/rows'

const MARKS: Record<PlanEntry['status'], { icon: LucideIcon; color: string; text: string }> = {
  done: { icon: CircleCheck, color: 'text-accent', text: 'text-text-tertiary' },
  working: { icon: CircleDot, color: 'text-accent', text: 'font-medium' },
  open: { icon: Circle, color: 'text-text-tertiary', text: 'text-text-secondary' },
}

function PlanStep({ entry }: { entry: PlanEntry }) {
  const mark = MARKS[entry.status]
  return (
    <li className="flex items-start gap-2.5 py-1">
      <Icon icon={mark.icon} className={classNames('mt-0.5', mark.color)} />
      <span className={classNames('min-w-0 wrap-anywhere', mark.text)}>
        <span className="sr-only">
          {STRINGS.steps.planStatus[entry.status]}
          {STRINGS.common.separators.colon}
        </span>
        {entry.text}
      </span>
    </li>
  )
}

export const PlanCard = memo(function PlanCard({ row }: { row: RowOf<'plan'> }) {
  const done = row.entries.filter(({ status }) => status === 'done').length
  return (
    <section
      aria-label={STRINGS.steps.plan}
      className="rounded-card border border-border bg-surface px-4 py-3"
    >
      <h3 className="mb-1 flex items-center justify-between font-medium">
        {STRINGS.steps.plan}
        {row.entries.length > 0 && (
          <span className="text-meta font-normal text-text-tertiary tabular-nums">
            {STRINGS.steps.planProgress(done, row.entries.length)}
          </span>
        )}
      </h3>
      {row.entries.length === 0 ? (
        <Markdown source={row.text} quiet />
      ) : (
        <ol>
          {row.entries.map((entry, index) => (
            <PlanStep key={`step-${String(index)}`} entry={entry} />
          ))}
        </ol>
      )}
    </section>
  )
})
