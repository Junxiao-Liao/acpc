import { GhostIcon } from 'lucide-react'
import { useState } from 'react'

import { ConversationActions } from '../../features/conversation/ConversationActions'
import { ConversationShell } from '../../features/conversation/ConversationShell'
import { FolderDetail } from '../../features/conversation/FolderDetail'
import { jumpControl, olderControl } from '../../features/conversation/historyControls'
import { ConversationPanel } from '../../features/conversation/panel/ConversationPanel'
import type { Fact } from '../../features/conversation/panel/Facts'
import { TurnStatus } from '../../features/conversation/transcript/TurnStatus'
import { useReportedActivity } from '../../features/frame/useReportedActivity'
import { Greeting } from '../../features/home/Greeting'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'
import { CloudModelMenu } from '../controls/CloudModelMenu'
import { nothingAsked } from '../projection/turnProjection'
import type { Conversation as Selection } from '../types'
import { ConversationFooter } from './ConversationFooter'
import { ConversationMenu, LeaveDialog } from './ConversationMenu'
import { ReplyPreview } from './ReplyPreview'
import { SessionControlMenus } from './SessionControlMenus'
import { SwitchHarnessDialog } from './SwitchHarnessDialog'
import { useHostedConversationView } from './useHostedConversationView'

const SETTLED_PREVIEWS = new Set(['idle', 'saved', 'failed', 'unknown'])

const shownEnd = (time: number) =>
  STRINGS.chat.conversation.ends(
    new Date(time).toLocaleTimeString(STRINGS.common.locale, {
      hour: '2-digit',
      minute: '2-digit',
    }),
  )

function conversationFacts(selection: Selection, harness: string | undefined): Fact[] {
  return [
    { label: STRINGS.chat.details.harness, value: harness ?? selection.harness },
    { label: STRINGS.chat.details.folder, value: selection.cwd, code: true },
  ]
}

function HeaderDetail({
  selection,
  expiresAt,
}: {
  selection: Selection
  expiresAt: number | null
}) {
  if (selection.kind === 'secret')
    return (
      <span className="flex shrink-0 items-center gap-1.5 text-meta text-text-tertiary">
        <Icon icon={GhostIcon} />
        {expiresAt !== null && shownEnd(expiresAt)}
      </span>
    )
  return <FolderDetail folder={selection.cwd} />
}

function StartGreeting({ temporary }: { temporary: boolean }) {
  return temporary ? (
    <Greeting title={STRINGS.home.temporaryGreeting} note={STRINGS.home.temporaryNote} />
  ) : (
    <Greeting title={STRINGS.home.greeting} />
  )
}

function isWorking({
  view,
  interactive,
  activeTurn,
}: ReturnType<typeof useHostedConversationView>) {
  if (interactive) return activeTurn
  return view.sending || (view.preview !== null && !SETTLED_PREVIEWS.has(view.preview.status))
}

export default function Conversation({
  selection,
  onClosed,
  onLeave,
  focusDecisionId = null,
  onDecisionFocusConsumed,
}: {
  selection: Selection
  onClosed: (id: string) => void
  onLeave: (selection: Selection) => Promise<void>
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const hosted = useHostedConversationView(selection, onClosed)
  const { view, panel, turns } = hosted
  const [asking, setAsking] = useState<'leave' | 'switch' | null>(null)
  const working = isWorking(hosted)
  useReportedActivity(selection.id, working)

  const starting =
    selection.kind !== 'cloud' &&
    view.ready &&
    view.rows.length === 0 &&
    !view.canLoadOlder &&
    nothingAsked(turns)
  const harness = hosted.slashState.harness ?? selection.harness
  const control =
    selection.kind === 'cloud' ? (
      <CloudModelMenu
        chatId={selection.id}
        idle={!working}
        refreshKey={view.sending}
        onSwitch={view.switchCloudTarget}
      />
    ) : (
      <SessionControlMenus hosted={hosted} harness={harness} />
    )

  return (
    <>
      <ConversationShell
        title={selection.title}
        detail={<HeaderDetail selection={selection} expiresAt={hosted.expiresAt} />}
        menu={
          <ConversationMenu
            selection={selection}
            canSwitchHarness={hosted.canSwitch && !view.closed}
            onDetails={panel.toggleDetails}
            onSwitchHarness={() => setAsking('switch')}
            onLeave={() => setAsking('leave')}
          />
        }
        actions={<ConversationActions panel={panel} workerRows={hosted.workerRows} />}
        intro={starting ? <StartGreeting temporary={selection.kind === 'secret'} /> : undefined}
        scrollRef={hosted.scrollRef}
        onScroll={hosted.onScroll}
        panel={
          <ConversationPanel
            panel={panel}
            conversationId={selection.id}
            facts={conversationFacts(selection, harness)}
            events={view.liveEvents}
            workers={hosted.workers}
            workerRows={hosted.workerRows}
          />
        }
        footer={
          <ConversationFooter
            selection={selection}
            hosted={hosted}
            control={control}
            starting={starting}
            focusDecisionId={focusDecisionId}
            onDecisionFocusConsumed={onDecisionFocusConsumed}
          />
        }
        loading={!view.ready && view.rows.length === 0 && view.notice === null}
        older={olderControl(view, hosted)}
        historyStart={
          view.earlierHistoryUnavailable
            ? STRINGS.chat.conversation.earlierHistoryUnavailable
            : undefined
        }
        events={view.events}
        rows={view.rows}
        workers={hosted.workers}
        onOpenWorker={panel.openWorker}
        onPreview={panel.openArtifact}
        afterTranscript={
          selection.kind === 'cloud' ? (
            <ReplyPreview preview={view.preview} />
          ) : (
            <TurnStatus turns={turns} />
          )
        }
        jump={jumpControl(view, hosted)}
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
