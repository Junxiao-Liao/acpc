import { Monitor, Plus, Search } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { CopyButton } from '../../interface/actions/CopyButton'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { Skeleton } from '../../interface/feedback/Skeleton'
import { Icon } from '../../interface/Icon'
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
  connectCommand,
  starting,
  onStart,
  onOpen,
}: {
  entries: readonly SessionEntry[] | null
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
      {entries === null && <LoadingSessions />}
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
          <label className="mb-3 flex h-10 items-center gap-2.5 rounded-control border border-border-strong bg-surface px-3 focus-within:border-text-tertiary touch:h-11">
            <Icon icon={Search} className="text-text-tertiary" />
            <input
              type="search"
              aria-label={STRINGS.sessions.search}
              placeholder={STRINGS.sessions.search}
              value={query}
              onChange={(event) => setQuery(event.currentTarget.value)}
              className="min-w-0 flex-1 bg-transparent outline-none touch:text-[1rem]"
            />
          </label>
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
