import { CircleAlert, Info, type LucideIcon, TriangleAlert } from 'lucide-react'
import { useCallback, useState } from 'react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { Button } from '../../interface/actions/Button'
import { classNames } from '../../interface/classNames'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { LoadProblem } from '../../interface/feedback/LoadProblem'
import { SegmentedControl } from '../../interface/fields/SegmentedControl'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'
import { type LogEntry, readLog } from './api'
import { useServerValue } from './useServerValue'

const TEXT = STRINGS.administration.log
const ENTRIES_OF_A_PAGE = 100

const MARKS: Record<LogEntry['level'], { icon: LucideIcon; color: string }> = {
  info: { icon: Info, color: 'text-text-tertiary' },
  warning: { icon: TriangleAlert, color: 'text-warning' },
  error: { icon: CircleAlert, color: 'text-danger' },
}

const FILTERS = [
  { value: 'everything', label: TEXT.everything },
  { value: 'problems', label: TEXT.problems },
] as const

type Filter = (typeof FILTERS)[number]['value']

const timeText = (milliseconds: number) =>
  new Date(milliseconds).toLocaleString(STRINGS.common.locale, {
    dateStyle: 'medium',
    timeStyle: 'medium',
  })

function Entry({ entry }: { entry: LogEntry }) {
  const { icon, color } = MARKS[entry.level]
  return (
    <div className="flex gap-3 px-4 py-3">
      <span className={classNames('mt-0.5 shrink-0', color)}>
        <Icon icon={icon} />
        <span className="sr-only">{TEXT.levels[entry.level]}</span>
      </span>
      <div className="min-w-0 flex-1">
        <p className="wrap-anywhere">{entry.text}</p>
        <time
          dateTime={new Date(entry.at_ms).toISOString()}
          className="text-meta text-text-tertiary tabular-nums"
        >
          {timeText(entry.at_ms)}
        </time>
        {entry.details !== '' && (
          <details className="mt-1 text-meta text-text-secondary">
            <summary className="cursor-pointer select-none touch:py-2">{TEXT.details}</summary>
            <pre className="mt-1 max-h-60 overflow-auto font-mono whitespace-pre-wrap wrap-anywhere">
              {entry.details}
            </pre>
          </details>
        )}
      </div>
    </div>
  )
}

function Entries({ onlyProblems }: { onlyProblems: boolean }) {
  const read = useCallback(
    (signal?: AbortSignal) => readLog({ onlyProblems, signal }),
    [onlyProblems],
  )
  const log = useServerValue(read)
  const [reachedStart, setReachedStart] = useState(false)
  if (log.value === null)
    return log.failed ? <LoadProblem text={TEXT.notLoaded} retry={log.load} /> : null
  const entries = log.value
  const oldest = entries.at(-1)
  if (oldest === undefined) return <EmptyState title={TEXT.nothing} />
  const showEarlier = () =>
    log.change(async () => {
      const earlier = await readLog({ onlyProblems, before: oldest.id })
      setReachedStart(earlier.length < ENTRIES_OF_A_PAGE)
      return [...entries, ...earlier]
    }, TEXT.notLoaded)
  return (
    <>
      <SettingGroup>
        {entries.map((entry) => (
          <Entry key={entry.id} entry={entry} />
        ))}
      </SettingGroup>
      {!reachedStart && entries.length >= ENTRIES_OF_A_PAGE && (
        <div className="mt-4 flex justify-center">
          <Button working={log.working} onClick={() => void showEarlier()}>
            {TEXT.earlier}
          </Button>
        </div>
      )}
    </>
  )
}

export function LogSettings() {
  const [filter, setFilter] = useState<Filter>('everything')
  return (
    <>
      <div className="mb-4">
        <SegmentedControl label={TEXT.show} value={filter} options={FILTERS} onChange={setFilter} />
      </div>
      <Entries key={filter} onlyProblems={filter === 'problems'} />
    </>
  )
}
