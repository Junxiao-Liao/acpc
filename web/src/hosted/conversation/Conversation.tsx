import { GhostIcon } from 'lucide-react'
import { type ReactNode, useEffect, useMemo, useState } from 'react'

import { ConversationActions } from '../../features/conversation/ConversationActions'
import { ConversationShell } from '../../features/conversation/ConversationShell'
import { ConversationPanel } from '../../features/conversation/panel/ConversationPanel'
import type { Fact } from '../../features/conversation/panel/Facts'
import { openReport } from '../../features/conversation/research/report/openReport'
import type { ResearchRequest } from '../../features/conversation/research/researchTypes'
import type { Row } from '../../features/conversation/timeline/rows'
import { nothingAsked } from '../../features/conversation/timeline/turnState'
import { useStopTurn } from '../../features/conversation/useStopTurn'
import { useReportedActivity } from '../../features/frame/useReportedActivity'
import { Greeting } from '../../features/home/Greeting'
import { type Agent, harnessName, modelName } from '../../features/models/agentNames'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'
import { CloudModelMenu } from '../controls/CloudModelMenu'
import { useChatTargets } from '../controls/useChatTargets'
import type { Conversation as Selection } from '../types'
import { ConversationMenu, LeaveDialog } from './ConversationMenu'
import { HostedFooter } from './HostedFooter'
import { PreviewedReply } from './PreviewedReply'
import { SessionControlMenus } from './SessionControlMenus'
import { SessionPlace } from './SessionPlace'
import { SwitchHarnessDialog } from './SwitchHarnessDialog'
import { type HostedConversation, useHostedConversationView } from './useHostedConversationView'

const SETTLED_PREVIEWS = new Set(['idle', 'saved', 'failed', 'unknown'])

const shownEnd = (time: number | null): string | undefined =>
  time === null
    ? undefined
    : new Date(time).toLocaleTimeString(STRINGS.common.locale, {
        hour: '2-digit',
        minute: '2-digit',
      })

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

const lastAsked = (rows: readonly Row[]): string | undefined => {
  const prompt = rows.findLast((row) => row.kind === 'prompt')
  return prompt?.kind === 'prompt' ? prompt.text : undefined
}

function HeaderDetail({
  selection,
  starting,
  expiresAt,
}: {
  selection: Selection
  starting: boolean
  expiresAt: number | null
}) {
  if (selection.kind !== 'secret' || starting) return null
  return (
    <span className="flex shrink-0 items-center gap-1.5 text-meta text-text-tertiary">
      <Icon icon={GhostIcon} />
      <span className="max-md:hidden">
        {STRINGS.chat.conversation.temporaryUntil(shownEnd(expiresAt))}
      </span>
      <span className="md:hidden">
        {STRINGS.chat.conversation.temporaryUntilShort(shownEnd(expiresAt))}
      </span>
    </span>
  )
}

function StartGreeting({ temporary, expiresAt }: { temporary: boolean; expiresAt: number | null }) {
  return temporary ? (
    <Greeting
      title={STRINGS.home.temporaryGreeting}
      note={STRINGS.home.temporaryNote(shownEnd(expiresAt))}
    />
  ) : (
    <Greeting title={STRINGS.home.greeting} />
  )
}

function isWorking({ view, interactive, turns }: HostedConversation) {
  if (interactive) return turns.active !== null
  return view.sending || (view.preview !== null && !SETTLED_PREVIEWS.has(view.preview.status))
}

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
  const working = isWorking(hosted)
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
  const chatTargets = useChatTargets(
    selection.kind === 'cloud' ? selection.id : undefined,
    view.sending,
  )
  const harness = hosted.slashState.harness ?? selection.harness ?? chatTargets.targets?.harness
  const control =
    selection.kind === 'cloud' ? (
      <CloudModelMenu
        chatTargets={chatTargets}
        idle={!working}
        openSignal={modelSignal}
        onSwitch={view.switchCloudTarget}
      />
    ) : (
      <SessionControlMenus hosted={hosted} offline={selection.offline === true} harness={harness} />
    )

  const turn = useStopTurn(hosted.interactive ? turns.active : null, view.stopTurn)
  const context = useMemo(
    () => ({
      folder: selection.cwd,
      openWorker: panel.openWorker,
      openResearch: panel.openResearch,
      openReport,
      turn,
      preview: panel.openArtifact,
      sendAgain: view.closed
        ? undefined
        : (text: string, research?: ResearchRequest) => void view.send(text, research),
      changeModel:
        selection.kind === 'cloud'
          ? () => setModelSignal((current) => current + 1)
          : hosted.openModelControl,
    }),
    [
      selection,
      panel.openWorker,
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
        detail={
          <HeaderDetail selection={selection} starting={starting} expiresAt={hosted.expiresAt} />
        }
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
        intro={
          starting ? (
            <StartGreeting temporary={selection.kind === 'secret'} expiresAt={hosted.expiresAt} />
          ) : undefined
        }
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
        loading={!view.ready && view.rows.length === 0 && view.notice === null}
        historyStart={
          view.earlierHistoryUnavailable
            ? STRINGS.chat.conversation.earlierHistoryUnavailable
            : undefined
        }
        asking={hosted.approvals.length + hosted.forms.length > 0}
        rows={view.rows}
        turns={selection.kind === 'cloud' ? undefined : turns}
        workers={hosted.workers}
        afterTranscript={
          selection.kind === 'cloud' && (
            <PreviewedReply preview={view.preview} asked={lastAsked(view.rows)} />
          )
        }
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
