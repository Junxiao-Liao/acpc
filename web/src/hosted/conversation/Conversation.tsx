import { GhostIcon } from 'lucide-react'
import { type ReactNode, useEffect, useMemo, useState } from 'react'

import { ConversationActions, TierBadge } from '../../features/conversation/ConversationActions'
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

const emptyFactsOf = (
  harness: string | undefined,
  model: string | undefined,
  modelNameGiven: string | undefined,
) => [
  { label: STRINGS.chat.emptyConversation.harness, value: harness ? harnessName(harness) : '' },
  {
    label: STRINGS.chat.emptyConversation.model,
    value: model ? modelName(model, modelNameGiven) : '',
  },
]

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

const canShowEmpty = (
  selection: Selection,
  view: HostedConversation['view'],
  turns: HostedConversation['turns'],
): boolean =>
  selection.kind !== 'cloud' &&
  selection.offline !== true &&
  view.ready &&
  view.rows.length === 0 &&
  !view.canLoadOlder &&
  nothingAsked(turns)

function useConversationContextValue(
  selection: Selection,
  isCloud: boolean,
  working: boolean,
  panel: HostedConversation['panel'],
  turn: ReturnType<typeof useStopTurn>,
  view: HostedConversation['view'],
  changeModel: () => void,
) {
  const sendAgain =
    view.closed || (isCloud && working)
      ? undefined
      : (text: string, research?: ResearchRequest) => void view.send(text, research)
  return useMemo(
    () => ({
      folder: selection.cwd,
      openWorker: panel.openWorker,
      openBoard: panel.openBoard,
      openResearch: panel.openResearch,
      openReport,
      turn,
      preview: panel.openArtifact,
      sendAgain,
      changeModel,
    }),
    [
      selection.cwd,
      panel.openWorker,
      panel.openBoard,
      panel.openResearch,
      panel.openArtifact,
      turn,
      sendAgain,
      changeModel,
    ],
  )
}

type ScreenProps = {
  selection: Selection
  hosted: HostedConversation
  onLeave: (selection: Selection) => Promise<void>
  focusDecisionId: string | null
  onDecisionFocusConsumed?: () => void
}

function useHostedScreenState(selection: Selection, hosted: HostedConversation) {
  const { view, panel, turns } = hosted
  const [asking, setAsking] = useState<'leave' | 'switch' | null>(null)
  const [modelSignal, setModelSignal] = useState(0)
  const isCloud = selection.kind === 'cloud'
  const active = activeTurn(hosted)
  const working = active !== null || (isCloud && view.sending)
  useReportedActivity(selection.id, working)
  const starting = canShowEmpty(selection, view, turns)
  const chatTargets = useChatTargets(isCloud ? selection.id : undefined)
  const harness =
    hosted.slashState.harness ?? selection.harness ?? chatTargets.targets?.harness ?? undefined
  const emptyModel = hosted.currentModel?.id ?? chatTargets.targets?.model ?? undefined
  const emptyModelName = hosted.currentModel?.name
  const turn = useStopTurn(active, view.stopTurn)
  const changeModel = isCloud ? () => setModelSignal((n) => n + 1) : hosted.openModelControl
  const context = useConversationContextValue(
    selection,
    isCloud,
    working,
    panel,
    turn,
    view,
    changeModel,
  )
  const control = isCloud ? (
    <CloudModelMenu
      chatTargets={chatTargets}
      openSignal={modelSignal}
      onSwitch={view.switchCloudTarget}
    />
  ) : (
    <SessionControlMenus hosted={hosted} offline={selection.offline === true} harness={harness} />
  )
  return {
    asking,
    setAsking,
    isCloud,
    starting,
    harness,
    emptyModel,
    emptyModelName,
    turn,
    context,
    control,
  }
}

function ConversationScreen({
  selection,
  hosted,
  onLeave,
  focusDecisionId,
  onDecisionFocusConsumed,
}: ScreenProps) {
  const { view, panel, turns } = hosted
  const s = useHostedScreenState(selection, hosted)
  const facts = conversationFacts(selection, {
    harness: s.harness,
    model: hosted.currentModel?.id ?? s.emptyModel,
    givenName: hosted.currentModel?.name ?? s.emptyModelName,
  })
  const empty = {
    title: selection.title,
    facts: emptyFactsOf(s.harness, s.emptyModel, s.emptyModelName),
    onChooseModel: s.context.changeModel,
  }
  return (
    <>
      <ConversationShell
        title={selection.title}
        detail={<HeaderDetail selection={selection} starting={s.starting} />}
        place={placeOf(selection)}
        menu={
          <ConversationMenu
            selection={selection}
            canSwitchHarness={hosted.canSwitch && !view.closed}
            onDetails={panel.toggleDetails}
            onSwitchHarness={() => s.setAsking('switch')}
            onLeave={() => s.setAsking('leave')}
          />
        }
        status={
          <TierBadge
            harness={s.harness}
            model={s.emptyModel}
            modelNameGiven={s.emptyModelName}
            workerRows={hosted.workerRows}
          />
        }
        actions={
          <ConversationActions
            panel={panel}
            workerRows={hosted.workerRows}
            changes={hosted.changes}
          />
        }
        intro={s.starting ? <StartGreeting temporary={selection.kind === 'secret'} /> : undefined}
        empty={empty}
        context={s.context}
        scroll={hosted.scroll}
        history={view}
        panel={
          <ConversationPanel
            panel={panel}
            conversationId={selection.id}
            facts={facts}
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
            control={s.control}
            starting={s.starting}
            turn={s.turn}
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
        turns={s.isCloud ? undefined : turns}
        workers={hosted.workers}
        boards={hosted.boards}
        afterTranscript={s.isCloud ? <PreviewedReply preview={view.preview} /> : undefined}
      />
      {s.asking === 'switch' && (
        <SwitchHarnessDialog onSwitch={view.switchHarness} onClose={() => s.setAsking(null)} />
      )}
      {s.asking === 'leave' && (
        <LeaveDialog
          selection={selection}
          onConfirm={() => onLeave(selection)}
          onClose={() => s.setAsking(null)}
        />
      )}
    </>
  )
}

export default function Conversation(props: {
  selection: Selection
  onClosed: (id: string) => void
  onLeave: (selection: Selection) => Promise<void>
  onMissing: (id: string) => void
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const {
    selection,
    onClosed,
    onLeave,
    onMissing,
    focusDecisionId = null,
    onDecisionFocusConsumed,
  } = props
  const hosted = useHostedConversationView(selection, onClosed)
  useEffect(() => {
    if (hosted.view.missing) onMissing(selection.id)
  }, [hosted.view.missing, onMissing, selection.id])
  return (
    <ConversationScreen
      selection={selection}
      hosted={hosted}
      onLeave={onLeave}
      focusDecisionId={focusDecisionId}
      onDecisionFocusConsumed={onDecisionFocusConsumed}
    />
  )
}
