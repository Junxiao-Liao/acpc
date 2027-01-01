import { type ReactNode, useMemo } from 'react'

import { usedKeyboard } from '../../interface/focus'
import { STRINGS } from '../../strings'
import { BoardsContext, type BoardsState } from './boards/BoardsContext'
import { type ConversationActionsValue, ConversationContext } from './ConversationContext'
import { ConversationFrame, type ConversationFrameProps } from './ConversationFrame'
import { COMPOSER_AREA_ID } from './composer/Composer'
import { LoadingConversation } from './LoadingConversation'
import { ReportOfRoute } from './research/report/ReportOfRoute'
import type { Row } from './timeline/rows'
import { nothingAsked, type TurnState } from './timeline/turnState'
import { type ConversationHistory, EarlierMessages } from './transcript/EarlierMessages'
import { EmptyConversation } from './transcript/EmptyConversation'
import { Transcript } from './transcript/Transcript'
import { TurnStatus } from './transcript/TurnStatus'
import type { ConversationScroll } from './useConversationScroll'
import type { WorkerNode } from './workers'
import { WorkersContext } from './workers/WorkersContext'

type EmptyState = {
  title: string
  facts: readonly { label: string; value: string }[]
  onChooseModel?: () => void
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
  boards: BoardsState
  context: ConversationActionsValue
  afterTranscript?: ReactNode
  empty?: EmptyState
}

const stepsAreRunning = (rows: readonly Row[]): boolean => {
  const last = rows[rows.length - 1]?.kind
  return last === 'tool' || last === 'thought' || last === 'research'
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
  boards,
  context,
  afterTranscript,
  empty,
  ...frame
}: ConversationShellProps) {
  const workersById = useMemo(
    () => new Map(workers.map((worker) => [worker.id, worker])),
    [workers],
  )
  const jumpToLatest = () => {
    scroll.follow()
    if (usedKeyboard()) document.getElementById(COMPOSER_AREA_ID)?.focus({ preventScroll: true })
  }
  const showEmpty =
    !loading &&
    rows.length === 0 &&
    !history.canLoadOlder &&
    historyStart === undefined &&
    (turns === undefined || nothingAsked(turns)) &&
    !afterTranscript &&
    empty !== undefined
  return (
    <ConversationContext value={context}>
      <WorkersContext value={workersById}>
        <BoardsContext value={boards}>
          <ConversationFrame
            {...frame}
            intro={
              showEmpty && frame.intro === undefined ? (
                <EmptyConversation {...empty} />
              ) : (
                frame.intro
              )
            }
            label={STRINGS.chat.conversation.conversation}
            scroll={scroll}
            jump={
              scroll.away
                ? { label: STRINGS.chat.history.jumpToLatest, go: jumpToLatest }
                : undefined
            }
          >
            <EarlierMessages history={history} area={scroll.areaRef} text={historyStart} />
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
        </BoardsContext>
      </WorkersContext>
    </ConversationContext>
  )
}
