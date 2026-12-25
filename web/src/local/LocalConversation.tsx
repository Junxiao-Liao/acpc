import { ConversationActions } from '../features/conversation/ConversationActions'
import { ConversationShell } from '../features/conversation/ConversationShell'
import { FolderDetail } from '../features/conversation/FolderDetail'
import { jumpControl, olderControl } from '../features/conversation/historyControls'
import { ConversationPanel } from '../features/conversation/panel/ConversationPanel'
import { TurnStatus } from '../features/conversation/transcript/TurnStatus'
import { useReportedActivity } from '../features/frame/useReportedActivity'
import { Greeting } from '../features/home/Greeting'
import { nothingAsked } from '../hosted/projection/turnProjection'
import { STRINGS } from '../strings'
import type { Harness, Summary } from './api'
import { LocalControlMenus } from './conversation/LocalControlMenus'
import { LocalConversationFooter } from './conversation/LocalConversationFooter'
import { LocalConversationMenu, RemoteControlButton } from './conversation/LocalConversationMenu'
import { RemoteControlDialog } from './conversation/RemoteControlDialog'
import { useLocalConversationView } from './conversation/useLocalConversationView'

type Props = {
  id: string
  session: Summary | undefined
  active: boolean
  busy: boolean
  harnesses: Harness[]
  onResume: () => Promise<boolean>
  onRelease: () => void
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}

export default function LocalConversation({
  id,
  session,
  active,
  busy,
  harnesses,
  onResume,
  onRelease,
  focusDecisionId = null,
  onDecisionFocusConsumed,
}: Props) {
  const view = useLocalConversationView({
    id,
    active,
    busy,
    harnessSlug: session?.harness,
    harnesses,
    onResume,
  })
  useReportedActivity(id, active && view.turns.active !== null)
  const { panel } = view
  const harness = view.slashState.harness ?? session?.harness
  const model = view.liveControls.model ?? view.controlsState.controls?.current_model
  const starting =
    view.ready && view.rows.length === 0 && !view.canLoadOlder && nothingAsked(view.turns)

  return (
    <>
      <ConversationShell
        title={session?.title ?? STRINGS.works.localWorkspace.untitled}
        detail={<FolderDetail folder={session?.cwd} />}
        menu={
          <LocalConversationMenu
            view={view}
            active={active}
            busy={busy}
            harness={harness}
            harnesses={harnesses}
            onResume={() => void onResume()}
            onRelease={onRelease}
          />
        }
        actions={
          <>
            {active && <RemoteControlButton view={view} />}
            <ConversationActions panel={panel} workerRows={view.workerRows} />
          </>
        }
        intro={starting ? <Greeting title={STRINGS.home.greeting} /> : undefined}
        scrollRef={view.scrollRef}
        onScroll={view.saveScroll}
        panel={
          <ConversationPanel
            panel={panel}
            conversationId={id}
            facts={[
              { label: STRINGS.chat.details.harness, value: harness },
              { label: STRINGS.chat.details.model, value: model },
              { label: STRINGS.chat.details.folder, value: session?.cwd, code: true },
            ]}
            events={view.liveEvents}
            workers={view.workers}
            workerRows={view.workerRows}
          />
        }
        footer={
          <LocalConversationFooter
            id={id}
            view={view}
            active={active}
            busy={busy}
            control={active && <LocalControlMenus view={view} busy={busy} harness={harness} />}
            starting={starting}
            focusDecisionId={focusDecisionId}
            onDecisionFocusConsumed={onDecisionFocusConsumed}
          />
        }
        loading={!view.ready && view.rows.length === 0 && !view.failed}
        older={olderControl(view, view)}
        events={view.events}
        rows={view.rows}
        workers={view.workers}
        onOpenWorker={panel.openWorker}
        onPreview={panel.openArtifact}
        afterTranscript={active && <TurnStatus turns={view.turns} />}
        jump={jumpControl(view, view)}
      />
      {view.showBridge && active && (
        <RemoteControlDialog
          onConnect={view.actions.connectBridge}
          onClose={() => view.setShowBridge(false)}
        />
      )}
    </>
  )
}
