import { Monitor, Server } from 'lucide-react'

import { classNames } from '../../interface/classNames'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { Icon } from '../../interface/Icon'
import { ListRow } from '../../interface/layout/ListRow'
import { joinParts, STRINGS } from '../../strings'
import { shownTime } from '../frame/conversationEntry'
import { harnessName } from '../models/agentNames'
import { routeAddress } from '../navigation/routes'
import { type SessionEntry, type SessionState, sessionState } from './sessionEntry'

const DOTS = { waiting: 'waiting', working: 'working', idle: 'online', offline: 'offline' } as const

const WORD_STYLES: Record<SessionState, string> = {
  waiting: 'font-medium text-warning',
  working: 'text-accent',
  idle: 'text-text-tertiary',
  offline: 'text-text-tertiary',
}

function Leading({ entry, state }: { entry: SessionEntry; state: SessionState }) {
  const dot = <StatusDot state={DOTS[state]} />
  if (entry.runsOn === undefined) return dot
  return (
    <span className="relative grid size-9 shrink-0 place-items-center rounded-control bg-surface-selected text-text-secondary">
      <Icon icon={entry.runsOn === 'server' ? Server : Monitor} />
      <span className="absolute -right-1 -bottom-1 grid place-items-center rounded-full bg-canvas p-0.5">
        {dot}
      </span>
    </span>
  )
}

export function SessionRow({ entry, onOpen }: { entry: SessionEntry; onOpen: () => void }) {
  const state = sessionState(entry)
  const word =
    state === 'offline' && entry.runsOn === undefined ? '' : STRINGS.sessions.states[state]
  return (
    <ListRow
      title={entry.title}
      hint={entry.folder}
      href={routeAddress(entry.route)}
      onSelect={onOpen}
      className="min-h-15 px-3 py-2.5"
      detail={joinParts([
        entry.place,
        entry.detail,
        entry.harness === undefined ? undefined : harnessName(entry.harness),
      ])}
      leading={<Leading entry={entry} state={state} />}
      trailing={
        <span className="flex shrink-0 flex-col items-end text-meta">
          <time
            dateTime={new Date(entry.changedAt).toISOString()}
            className="text-text-tertiary tabular-nums"
          >
            {shownTime(entry.changedAt, Date.now())}
          </time>
          {word !== '' && <span className={classNames(WORD_STYLES[state])}>{word}</span>}
        </span>
      }
    />
  )
}
