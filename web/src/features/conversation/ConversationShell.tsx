import { type ReactNode, useMemo } from 'react'

import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'
import { type ConversationActionsValue, ConversationContext } from './ConversationContext'
import { ConversationFrame, type ConversationFrameProps } from './ConversationFrame'
import { LoadingConversation } from './LoadingConversation'
import { ReportOfRoute } from './research/report/ReportOfRoute'
import type { Row } from './timeline/rows'
import type { TurnState } from './timeline/turnState'
import { Transcript } from './transcript/Transcript'
import { TurnStatus } from './transcript/TurnStatus'
import type { ConversationScroll } from './useConversationScroll'
import type { WorkerNode } from './workers'
import { WorkersContext } from './workers/WorkersContext'

export type ConversationHistory = {
  canLoadOlder: boolean
  loadingOlder: boolean
  loadOlder: () => void
  atLatest: boolean
  returnToLatest: () => void
}

type ConversationShellProps = Omit<
  ConversationFrameProps,
  'children' | 'label' | 'scroll' | 'jump'
> & {
  loading: boolean
  scroll: ConversationScroll
  history: ConversationHistory
  historyStart?: string
  rows: readonly Row[]
  turns?: TurnState
  asking: boolean
  workers: readonly WorkerNode[]
  context: ConversationActionsValue
  afterTranscript?: ReactNode
}

const stepsAreRunning = (rows: readonly Row[]): boolean => {
  const last = rows[rows.length - 1]?.kind
  return last === 'tool' || last === 'thought' || last === 'research'
}

function jumpTo(history: ConversationHistory, scroll: ConversationScroll) {
  if (!scroll.away && history.atLatest) return undefined
  return {
    label: history.atLatest
      ? STRINGS.chat.history.jumpToLatest
      : STRINGS.chat.history.returnToLatest,
    go: () => {
      history.returnToLatest()
      scroll.follow()
    },
  }
}

function HistoryStart({
  history,
  scroll,
  text,
}: {
  history: ConversationHistory
  scroll: ConversationScroll
  text?: string
}) {
  if (history.canLoadOlder)
    return (
      <div className="flex justify-center pb-4">
        <Button
          variant="ghost"
          size="small"
          working={history.loadingOlder}
          onClick={() => {
            scroll.keepPlace()
            history.loadOlder()
          }}
        >
          {STRINGS.chat.history.loadOlder}
        </Button>
      </div>
    )
  if (text === undefined) return null
  return <p className="pb-4 text-center text-note text-text-tertiary">{text}</p>
}

export function ConversationShell({
  loading,
  scroll,
  history,
  historyStart,
  rows,
  turns,
  asking,
  workers,
  context,
  afterTranscript,
  ...frame
}: ConversationShellProps) {
  const workersById = useMemo(
    () => new Map(workers.map((worker) => [worker.id, worker])),
    [workers],
  )
  return (
    <ConversationContext value={context}>
      <WorkersContext value={workersById}>
        <ConversationFrame
          {...frame}
          label={STRINGS.chat.conversation.conversation}
          scroll={scroll}
          jump={jumpTo(history, scroll)}
        >
          <HistoryStart history={history} scroll={scroll} text={historyStart} />
          {loading ? (
            <LoadingConversation />
          ) : (
            <Transcript rows={rows} active={turns !== undefined && turns.active !== null} />
          )}
          {afterTranscript}
          {turns !== undefined && (
            <TurnStatus turns={turns} asking={asking} stepsRunning={stepsAreRunning(rows)} />
          )}
        </ConversationFrame>
        <ReportOfRoute rows={rows} loading={loading} />
      </WorkersContext>
    </ConversationContext>
  )
}
