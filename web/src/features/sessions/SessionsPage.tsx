import { Monitor, Plus, Search } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { CopyButton } from '../../interface/actions/CopyButton'
import { Badge } from '../../interface/feedback/Badge'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { Skeleton } from '../../interface/feedback/Skeleton'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { Icon } from '../../interface/Icon'
import { ListRow } from '../../interface/layout/ListRow'
import { joinParts, STRINGS } from '../../strings'
import { type ConversationEntry, shownTime } from '../frame/conversationEntry'
import { Page } from '../frame/Page'
import { routeAddress } from '../navigation/routes'
import { matchesEveryWord } from '../search/matchesEveryWord'

export type SessionEntry = ConversationEntry & { harness?: string; place?: string }

type SessionState = 'waiting' | 'working' | 'idle' | 'offline'

const RANK: Record<SessionState, number> = { waiting: 0, working: 1, idle: 2, offline: 3 }

function sessionState(entry: SessionEntry): SessionState {
  if (entry.state === 'waiting') return 'waiting'
  if (entry.state === 'working') return 'working'
  return entry.online === true ? 'idle' : 'offline'
}

const searchedText = ({ title, detail, harness, place }: SessionEntry) =>
  [title, detail, harness, place].join(' ')

function SessionRow({ entry, onOpen }: { entry: SessionEntry; onOpen: () => void }) {
  const state = sessionState(entry)
  return (
    <ListRow
      title={entry.title}
      href={routeAddress(entry.route)}
      onSelect={onOpen}
      className="min-h-15 px-3 py-2.5"
      detail={joinParts([entry.harness, entry.place, entry.detail])}
      leading={
        <StatusDot state={state === 'idle' ? 'online' : state === 'offline' ? 'offline' : state} />
      }
      trailing={
        <span className="flex shrink-0 items-center gap-3 text-meta text-text-tertiary">
          {state === 'waiting' ? (
            <Badge tone="warning">{STRINGS.sessions.states.waiting}</Badge>
          ) : (
            <span className="max-md:hidden">{STRINGS.sessions.states[state]}</span>
          )}
          <span className="min-w-14 text-right tabular-nums">
            {shownTime(entry.changedAt, Date.now())}
          </span>
        </span>
      }
    />
  )
}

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
  const shown = (entries ?? [])
    .filter((entry) => matchesEveryWord(searchedText(entry), query))
    .sort((a, b) => RANK[sessionState(a)] - RANK[sessionState(b)] || b.changedAt - a.changedAt)
  const startButton = (
    <Button variant="primary" size="small" icon={Plus} working={starting} onClick={onStart}>
      {STRINGS.frame.newSession}
    </Button>
  )
  const connect: ReactNode = connectCommand !== undefined && (
    <div className="mt-4 flex flex-wrap items-center justify-center gap-x-2 gap-y-1 text-text-secondary">
      <span>{STRINGS.sessions.connect}</span>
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
