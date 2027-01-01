import { useMemo } from 'react'

import { ConversationActions, TierBadge } from '../features/conversation/ConversationActions'
import { ConversationShell } from '../features/conversation/ConversationShell'
import { FolderPlace } from '../features/conversation/FolderPlace'
import { ConversationPanel } from '../features/conversation/panel/ConversationPanel'
import { openReport } from '../features/conversation/research/report/openReport'
import type { ResearchRequest } from '../features/conversation/research/researchTypes'
import { nothingAsked } from '../features/conversation/timeline/turnState'
import { useStopTurn } from '../features/conversation/useStopTurn'
import { useReportedActivity } from '../features/frame/useReportedActivity'
import { Greeting } from '../features/home/Greeting'
import { harnessName, modelName } from '../features/models/agentNames'
import { routeAddress } from '../features/navigation/routes'
import { STRINGS } from '../strings'
import type { Continued, Harness, Summary } from './api'
import { LocalControlMenus } from './conversation/LocalControlMenus'
import { LocalConversationMenu } from './conversation/LocalConversationMenu'
import { LocalFooter } from './conversation/LocalFooter'
import { useLocalConversationView } from './conversation/useLocalConversationView'
import { RemoteControlButton } from './remoteControl/RemoteControlButton'
import { RemoteControlDialog } from './remoteControl/RemoteControlDialog'

const SIGN_IN_ADDRESS = routeAddress({ page: 'settings', section: 'harnesses' })

const localEmptyFacts = (
  harness: string | undefined,
  model: string | undefined,
  givenName: string | undefined,
) => [
  { label: STRINGS.chat.emptyConversation.harness, value: harness ? harnessName(harness) : '' },
  { label: STRINGS.chat.emptyConversation.model, value: model ? modelName(model, givenName) : '' },
]

type Props = {
  id: string
  session: Summary | undefined
  active: boolean
  busy: boolean
  canSwarm: boolean
  harnesses: Harness[]
  onResume: () => Promise<Continued>
  onRelease: () => void
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}

type View = ReturnType<typeof useLocalConversationView>

function LocalBody({ props, view }: { props: Props; view: View }) {
  const {
    id,
    session,
    active,
    busy,
    canSwarm,
    harnesses,
    onResume,
    onRelease,
    focusDecisionId = null,
    onDecisionFocusConsumed,
  } = props
  const { panel } = view
  const harness = view.slashState.harness ?? session?.harness
  const model = view.liveControls.model ?? view.controlsState.controls?.current_model
  const givenName = view.controlsState.controls?.models.find(({ id }) => id === model)?.name
  const starting =
    view.ready && view.rows.length === 0 && !view.canLoadOlder && nothingAsked(view.turns)
  const folder = session?.cwd
  const { send, cancelTurn } = view.actions
  const turn = useStopTurn(active ? view.turns.active : null, cancelTurn)
  const context = useMemo(
    () => ({
      folder,
      openWorker: panel.openWorker,
      openBoard: panel.openBoard,
      openResearch: panel.openResearch,
      openReport,
      turn,
      preview: panel.openArtifact,
      sendAgain: (text: string, research?: ResearchRequest) => void send(text, research),
      changeModel: active ? view.openModelControl : undefined,
      signInAddress: SIGN_IN_ADDRESS,
    }),
    [
      folder,
      panel.openWorker,
      panel.openBoard,
      panel.openResearch,
      panel.openArtifact,
      turn,
      send,
      active,
      view.openModelControl,
    ],
  )
  const title = session?.title ?? STRINGS.works.localWorkspace.untitled
  return (
    <>
      <ConversationShell
        title={title}
        place={folder ? <FolderPlace folder={folder} /> : undefined}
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
        status={
          <TierBadge
            harness={harness}
            model={model}
            modelNameGiven={givenName}
            workerRows={view.workerRows}
          />
        }
        actions={
          <>
            {active && <RemoteControlButton id={id} remote={view.remote} />}
            <ConversationActions
              panel={panel}
              workerRows={view.workerRows}
              changes={view.changes}
            />
          </>
        }
        intro={starting ? <Greeting title={STRINGS.home.greeting} /> : undefined}
        empty={{
          title,
          facts: localEmptyFacts(harness, model, givenName),
          onChooseModel: active ? view.openModelControl : undefined,
        }}
        context={context}
        scroll={view.scroll}
        history={view}
        panel={
          <ConversationPanel
            panel={panel}
            conversationId={id}
            facts={[
              { label: STRINGS.chat.details.harness, value: harness && harnessName(harness) },
              { label: STRINGS.chat.details.model, value: model && modelName(model, givenName) },
              { label: STRINGS.chat.details.folder, value: session?.cwd, code: true },
            ]}
            events={view.liveEvents}
            everyEvent={view.everyEvent}
            rows={view.rows}
            changes={view.changes}
            boards={view.boards}
            complete={!view.canLoadOlder}
            workers={view.workers}
            workerRows={view.workerRows}
          />
        }
        footer={
          <LocalFooter
            view={view}
            active={active}
            busy={busy}
            canSwarm={canSwarm}
            control={active && <LocalControlMenus view={view} busy={busy} harness={harness} />}
            starting={starting}
            turn={turn}
            focusDecisionId={focusDecisionId}
            onDecisionFocusConsumed={onDecisionFocusConsumed}
          />
        }
        loading={!view.ready && view.rows.length === 0 && !view.failed}
        asking={view.approvals.length + view.forms.length > 0}
        rows={view.rows}
        turns={view.turns}
        workers={view.workers}
        boards={view.boards}
      />
      {view.remote.asking && active && <RemoteControlDialog remote={view.remote} />}
    </>
  )
}

export default function LocalConversation(props: Props) {
  const view = useLocalConversationView({
    id: props.id,
    active: props.active,
    busy: props.busy,
    harnessSlug: props.session?.harness,
    onResume: props.onResume,
  })
  useReportedActivity(props.id, props.active && view.turns.active !== null)
  return <LocalBody props={props} view={view} />
}
