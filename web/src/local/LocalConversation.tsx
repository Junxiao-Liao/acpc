import { useMemo } from 'react'

import { ConversationActions } from '../features/conversation/ConversationActions'
import { ConversationShell } from '../features/conversation/ConversationShell'
import { FolderDetail } from '../features/conversation/FolderDetail'
import { ConversationPanel } from '../features/conversation/panel/ConversationPanel'
import { nothingAsked } from '../features/conversation/timeline/turnState'
import { useReportedActivity } from '../features/frame/useReportedActivity'
import { Greeting } from '../features/home/Greeting'
import { routeAddress } from '../features/navigation/routes'
import { STRINGS } from '../strings'
import type { Harness, Summary } from './api'
import { LocalControlMenus } from './conversation/LocalControlMenus'
import { LocalConversationMenu, RemoteControlButton } from './conversation/LocalConversationMenu'
import { LocalFooter } from './conversation/LocalFooter'
import { RemoteControlDialog } from './conversation/RemoteControlDialog'
import { useLocalConversationView } from './conversation/useLocalConversationView'

const SIGN_IN_ADDRESS = routeAddress({ page: 'settings', section: 'harnesses' })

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

  const folder = session?.cwd
  const { send } = view.actions
  const context = useMemo(
    () => ({
      folder,
      openWorker: panel.openWorker,
      preview: panel.openArtifact,
      sendAgain: (text: string) => void send(text),
      changeModel: active ? view.openModelControl : undefined,
      signInAddress: SIGN_IN_ADDRESS,
    }),
    [folder, panel.openWorker, panel.openArtifact, send, active, view.openModelControl],
  )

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
        context={context}
        scroll={view.scroll}
        history={view}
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
            everyEvent={view.everyEvent}
            workers={view.workers}
            workerRows={view.workerRows}
          />
        }
        footer={
          <LocalFooter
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
        asking={view.approvals.length + view.forms.length > 0}
        rows={view.rows}
        turns={view.turns}
        workers={view.workers}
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
