import { Monitor, Plus } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { CopyButton } from '../../interface/actions/CopyButton'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { LoadProblem, type LoadProblemProps } from '../../interface/feedback/LoadProblem'
import { Skeleton } from '../../interface/feedback/Skeleton'
import { SearchField } from '../../interface/fields/SearchField'
import { STRINGS } from '../../strings'
import { Page } from '../frame/Page'
import { SessionRow } from './SessionRow'
import { foundSessions, type SessionEntry } from './sessionEntry'

function LoadingSessions() {
  return (
    <div role="status" className="flex flex-col gap-3">
      <span className="sr-only">{STRINGS.frame.loading}</span>
      {[1, 2, 3, 4].map((key) => (
        <Skeleton key={key} className="h-13" />
      ))}
    </div>
  )
}

export function SessionsPage({
  entries,
  problem,
  connectCommand,
  starting,
  onStart,
  onOpen,
}: {
  entries: readonly SessionEntry[] | null
  problem?: LoadProblemProps
  connectCommand?: string
  starting: boolean
  onStart: () => void
  onOpen: (entry: SessionEntry) => void
}) {
  const [query, setQuery] = useState('')
  const shown = foundSessions(entries ?? [], query)
  const startButton = (
    <Button variant="primary" size="small" icon={Plus} working={starting} onClick={onStart}>
      {STRINGS.frame.newSession}
    </Button>
  )
  const connect: ReactNode = connectCommand !== undefined && (
    <div className="mt-4 flex flex-wrap items-center justify-center gap-x-2 gap-y-1 text-text-secondary">
      <span className="text-center text-balance">{STRINGS.sessions.connect}</span>
      <span className="inline-flex items-center gap-1 rounded-control border border-border bg-surface py-0.5 pr-0.5 pl-2.5 font-mono text-meta text-text">
        {connectCommand}
        <CopyButton text={connectCommand} />
      </span>
    </div>
  )
  return (
    <Page
      title={STRINGS.frame.sessions}
      width="reading"
      actions={entries?.length === 0 ? null : startButton}
    >
      {entries === null &&
        (problem === undefined ? <LoadingSessions /> : <LoadProblem {...problem} />)}
      {entries?.length === 0 && (
        <EmptyState
          icon={Monitor}
          title={STRINGS.sessions.empty}
          text={connect}
          action={startButton}
        />
      )}
      {entries !== null && entries.length > 0 && (
        <>
          <div className="mb-3">
            <SearchField label={STRINGS.sessions.search} value={query} onChange={setQuery} />
          </div>
          <ul className="flex flex-col gap-0.5">
            {shown.map((entry) => (
              <li key={entry.id}>
                <SessionRow entry={entry} onOpen={() => onOpen(entry)} />
              </li>
            ))}
          </ul>
          {shown.length === 0 && (
            <p className="py-8 text-center text-text-tertiary">{STRINGS.sessions.noMatch}</p>
          )}
          {connect !== false && <div className="mt-8 border-t border-border pt-2">{connect}</div>}
        </>
      )}
    </Page>
  )
}
