import { ListChecks } from 'lucide-react'
import { memo, useCallback, useState } from 'react'

import { STRINGS } from '../../../strings'
import { sameRows } from '../timeline/sameRows'
import { callFailed, settled } from '../timeline/toolCall'
import type { StepRow } from '../timeline/turns'
import { RowButton } from './RowButton'
import { DecisionStepRow, StepLabel, ThoughtStepRow, ToolStepRow } from './StepRows'
import { durationText, secondsBetween, stepsSummary, thoughtText } from './stepText'

const MAX_STANDING_ROWS = 3

const isWorking = (row: StepRow): boolean =>
  (row.kind === 'tool' && !settled(row.call.status)) || (row.kind === 'thought' && !row.ended)

const standsOut = (row: StepRow): boolean =>
  row.kind === 'decision' || (row.kind === 'tool' && callFailed(row.call))

function StepOfGroup({
  row,
  active,
  open,
  onToggle,
}: {
  row: StepRow
  active: boolean
  open: boolean
  onToggle: (key: string) => void
}) {
  if (row.kind === 'decision') return <DecisionStepRow row={row} open={open} onToggle={onToggle} />
  const working = active && isWorking(row)
  return row.kind === 'tool' ? (
    <ToolStepRow row={row} working={working} open={open} onToggle={onToggle} />
  ) : (
    <ThoughtStepRow row={row} working={working} open={open} onToggle={onToggle} />
  )
}

function toggledKey(keys: ReadonlySet<string>, key: string): ReadonlySet<string> {
  const next = new Set(keys)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  return next
}

function groupSeconds(rows: readonly StepRow[]): number {
  const times = rows.flatMap((row) => {
    if (row.kind === 'decision') return []
    const { startedAt, endedAt } = row.kind === 'tool' ? row.call : row
    return startedAt === undefined || endedAt === undefined ? [] : [{ startedAt, endedAt }]
  })
  if (times.length === 0) return 0
  return secondsBetween(
    Math.min(...times.map(({ startedAt }) => startedAt)),
    Math.max(...times.map(({ endedAt }) => endedAt)),
  )
}

const waitingText = (current: StepRow | undefined): string | undefined =>
  current?.kind === 'tool' && current.call.status === 'waiting' ? STRINGS.steps.waiting : undefined

function GroupLabel({ rows, current }: { rows: readonly StepRow[]; current?: StepRow }) {
  if (current?.kind === 'tool') return <StepLabel call={current.call} />
  if (current?.kind === 'thought') return STRINGS.steps.thinking
  return rows.some((row) => row.kind === 'tool') ? stepsSummary(rows) : thoughtText(rows)
}

export const StepGroup = memo(
  function StepGroup({ rows, active }: { rows: readonly StepRow[]; active: boolean }) {
    const [open, setOpen] = useState(false)
    const [openRows, setOpenRows] = useState<ReadonlySet<string>>(() => new Set())
    const toggleRow = useCallback(
      (key: string) => setOpenRows((current) => toggledKey(current, key)),
      [],
    )
    const toggleGroup = () => {
      if (open) setOpenRows(new Set())
      setOpen(!open)
    }
    const grouped = rows.length > 1
    const current = grouped && active ? rows.findLast(isWorking) : undefined
    const standing = new Set(
      rows
        .filter(standsOut)
        .slice(-MAX_STANDING_ROWS)
        .map((row) => row.key),
    )
    const shown =
      !grouped || open ? rows : rows.filter((row) => standing.has(row.key) || openRows.has(row.key))
    return (
      <div>
        {grouped && (
          <RowButton
            icon={ListChecks}
            open={open}
            onToggle={toggleGroup}
            working={active}
            result={active ? waitingText(current) : durationText(groupSeconds(rows))}
          >
            <GroupLabel rows={rows} current={current} />
          </RowButton>
        )}
        {shown.length > 0 && (
          <ol className={grouped ? 'ml-2 border-l border-border pl-4.5' : undefined}>
            {shown.map((row) => (
              <StepOfGroup
                key={row.key}
                row={row}
                active={active}
                open={openRows.has(row.key)}
                onToggle={toggleRow}
              />
            ))}
          </ol>
        )}
      </div>
    )
  },
  (before, after) => before.active === after.active && sameRows(before.rows, after.rows),
)
