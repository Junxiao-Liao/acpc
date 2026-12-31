import { GhostIcon } from 'lucide-react'
import { type ReactNode, useEffect, useMemo, useState } from 'react'

import { ConversationActions } from '../../features/conversation/ConversationActions'
import { ConversationShell } from '../../features/conversation/ConversationShell'
import { ConversationPanel } from '../../features/conversation/panel/ConversationPanel'
import type { Fact } from '../../features/conversation/panel/Facts'
import { openReport } from '../../features/conversation/research/report/openReport'
import type { ResearchRequest } from '../../features/conversation/research/researchTypes'
import { type ActiveTurn, nothingAsked } from '../../features/conversation/timeline/turnState'
import { useStopTurn } from '../../features/conversation/useStopTurn'
import { useReportedActivity } from '../../features/frame/useReportedActivity'
import { Greeting } from '../../features/home/Greeting'
import { type Agent, harnessName, modelName } from '../../features/models/agentNames'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'
import { CloudModelMenu } from '../controls/CloudModelMenu'
import { useChatTargets } from '../controls/useChatTargets'
import type { AttemptPreview, Conversation as Selection } from '../types'
import { ConversationMenu, LeaveDialog } from './ConversationMenu'
import { HostedFooter } from './HostedFooter'
import { PreviewedReply } from './PreviewedReply'
import { SessionControlMenus } from './SessionControlMenus'
import { SessionPlace } from './SessionPlace'
import { SwitchHarnessDialog } from './SwitchHarnessDialog'
import { isRunning } from './state/stream/attemptPreview'
import { type HostedConversation, useHostedConversationView } from './useHostedConversationView'

function conversationFacts(selection: Selection, { harness, model, givenName }: Agent): Fact[] {
  return [
    { label: STRINGS.chat.details.harness, value: harness && harnessName(harness) },
    { label: STRINGS.chat.details.model, value: model && modelName(model, givenName) },
    { label: STRINGS.chat.details.computer, value: selection.computer },
    { label: STRINGS.chat.details.folder, value: selection.cwd, code: true },
  ]
}

const placeOf = (selection: Selection): ReactNode =>
  selection.kind === 'work' && selection.cwd !== undefined ? (
    <SessionPlace selection={selection} folder={selection.cwd} />
  ) : undefined

const runningReply = (attempt: AttemptPreview | null): ActiveTurn | null => {
  const id = attempt?.turn_id ?? attempt?.request_id
  return id && isRunning(attempt) ? { id, stopping: false } : null
}

function HeaderDetail({ selection, starting }: { selection: Selection; starting: boolean }) {
  if (selection.kind !== 'secret' || starting) return null
  return (
    <span className="flex shrink-0 items-center gap-1.5 text-meta text-text-tertiary">
      <Icon icon={GhostIcon} />
      {STRINGS.chat.conversation.notSaved}
    </span>
  )
}

function StartGreeting({ temporary }: { temporary: boolean }) {
  return temporary ? (
    <Greeting title={STRINGS.home.temporaryGreeting} note={STRINGS.chat.conversation.notSaved} />
  ) : (
    <Greeting title={STRINGS.home.greeting} />
  )
}

const activeTurn = ({ view, interactive, turns }: HostedConversation): ActiveTurn | null =>
  interactive ? turns.active : runningReply(view.preview)

export default function Conversation({
  selection,
  onClosed,
  onLeave,
  onMissing,
  focusDecisionId = null,
  onDecisionFocusConsumed,
}: {
  selection: Selection
  onClosed: (id: string) => void
  onLeave: (selection: Selection) => Promise<void>
  onMissing: (id: string) => void
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const hosted = useHostedConversationView(selection, onClosed)
  const { view, panel, turns } = hosted
  const [asking, setAsking] = useState<'leave' | 'switch' | null>(null)
  const [modelSignal, setModelSignal] = useState(0)
  const isCloud = selection.kind === 'cloud'
  const active = activeTurn(hosted)
  const working = active !== null || (isCloud && view.sending)
  useReportedActivity(selection.id, working)
  useEffect(() => {
    if (view.missing) onMissing(selection.id)
  }, [view.missing, onMissing, selection.id])

  const starting =
    selection.kind !== 'cloud' &&
    selection.offline !== true &&
    view.ready &&
    view.rows.length === 0 &&
    !view.canLoadOlder &&
    nothingAsked(turns)
  const chatTargets = useChatTargets(isCloud ? selection.id : undefined)
  const harness = hosted.slashState.harness ?? selection.harness ?? chatTargets.targets?.harness
  const control = isCloud ? (
    <CloudModelMenu
      chatTargets={chatTargets}
      openSignal={modelSignal}
      onSwitch={view.switchCloudTarget}
    />
  ) : (
    <SessionControlMenus hosted={hosted} offline={selection.offline === true} harness={harness} />
  )

  const turn = useStopTurn(active, view.stopTurn)
  const context = useMemo(
    () => ({
      folder: selection.cwd,
      openWorker: panel.openWorker,
      openBoard: panel.openBoard,
      openResearch: panel.openResearch,
      openReport,
      turn,
      preview: panel.openArtifact,
      sendAgain:
        view.closed || (isCloud && working)
          ? undefined
          : (text: string, research?: ResearchRequest) => void view.send(text, research),
      changeModel: isCloud
        ? () => setModelSignal((current) => current + 1)
        : hosted.openModelControl,
    }),
    [
      selection.cwd,
      isCloud,
      working,
      panel.openWorker,
      panel.openBoard,
      panel.openResearch,
      panel.openArtifact,
      turn,
      view.closed,
      view.send,
      hosted.openModelControl,
    ],
  )

  return (
    <>
      <ConversationShell
        title={selection.title}
        detail={<HeaderDetail selection={selection} starting={starting} />}
        place={placeOf(selection)}
        menu={
          <ConversationMenu
            selection={selection}
            canSwitchHarness={hosted.canSwitch && !view.closed}
            onDetails={panel.toggleDetails}
            onSwitchHarness={() => setAsking('switch')}
            onLeave={() => setAsking('leave')}
          />
        }
        actions={
          <ConversationActions
            panel={panel}
            workerRows={hosted.workerRows}
            changes={hosted.changes}
          />
        }
        intro={starting ? <StartGreeting temporary={selection.kind === 'secret'} /> : undefined}
        context={context}
        scroll={hosted.scroll}
        history={view}
        panel={
          <ConversationPanel
            panel={panel}
            conversationId={selection.id}
            facts={conversationFacts(selection, {
              harness,
              model: hosted.currentModel?.id ?? chatTargets.targets?.model,
              givenName: hosted.currentModel?.name,
            })}
            events={view.liveEvents}
            everyEvent={view.everyEvent}
            rows={view.rows}
            changes={hosted.changes}
            boards={hosted.boards}
            complete={!view.canLoadOlder}
            workers={hosted.workers}
            workerRows={hosted.workerRows}
          />
        }
        footer={
          <HostedFooter
            selection={selection}
            hosted={hosted}
            control={control}
            starting={starting}
            turn={turn}
            focusDecisionId={focusDecisionId}
            onDecisionFocusConsumed={onDecisionFocusConsumed}
          />
        }
        loading={
          !view.ready && view.rows.length === 0 && view.notice === null && view.preview === null
        }
        historyStart={
          view.earlierHistoryUnavailable
            ? STRINGS.chat.conversation.earlierHistoryUnavailable
            : undefined
        }
        asking={hosted.approvals.length + hosted.forms.length > 0}
        rows={view.rows}
        turns={isCloud ? undefined : turns}
        workers={hosted.workers}
        boards={hosted.boards}
        afterTranscript={isCloud && <PreviewedReply preview={view.preview} />}
      />
      {asking === 'switch' && (
        <SwitchHarnessDialog onSwitch={view.switchHarness} onClose={() => setAsking(null)} />
      )}
      {asking === 'leave' && (
        <LeaveDialog
          selection={selection}
          onConfirm={() => onLeave(selection)}
          onClose={() => setAsking(null)}
        />
      )}
    </>
  )
}
