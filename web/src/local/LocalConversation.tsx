import { ConversationShell } from '../features/conversation/ConversationShell'
import { DetailsInspector } from '../features/conversation/DetailsInspector'
import { WorkerInspectorSheet } from '../features/conversation/WorkerInspectorSheet'
import { ArtifactPane } from '../hosted/artifacts/ArtifactPane'
import { STRINGS } from '../strings'
import type { Harness } from './api'
import {
  LocalConversationActions,
  LocalConversationAttention,
  LocalConversationModelControl,
} from './conversation/LocalConversationChrome'
import { LocalConversationFooter } from './conversation/LocalConversationFooter'
import { useLocalConversationView } from './conversation/useLocalConversationView'

type Props = {
  id: string
  title?: string
  harnessSlug?: string
  active: boolean
  busy: boolean
  harnesses: Harness[]
  onResume: () => Promise<boolean>
  onRelease: () => void
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}

export function LocalConversation({
  id,
  title,
  harnessSlug,
  active,
  busy,
  harnesses,
  onResume,
  onRelease,
  focusDecisionId = null,
  onDecisionFocusConsumed,
}: Props) {
  const view = useLocalConversationView({ id, active, busy, harnessSlug, harnesses, onResume })
  const modelControl = active ? (
    <LocalConversationModelControl view={view} active={active} busy={busy} />
  ) : undefined
  const attention = <LocalConversationAttention view={view} id={id} />
  const actions = (
    <LocalConversationActions
      view={view}
      active={active}
      busy={busy}
      harnesses={harnesses}
      onResume={onResume}
      onRelease={onRelease}
    />
  )
  const footer = (
    <LocalConversationFooter
      id={id}
      title={title}
      view={view}
      active={active}
      busy={busy}
      modelControl={modelControl}
      focusDecisionId={focusDecisionId}
      onDecisionFocusConsumed={onDecisionFocusConsumed}
    />
  )

  return (
    <>
      <ConversationShell
        title={title ?? id.slice(0, 8)}
        label={STRINGS.works.localConversation.localOnThisDevice}
        attention={attention}
        actions={actions}
        scrollRef={view.scrollRef}
        onScroll={view.saveScroll}
        inspector={
          view.preview !== null ? (
            <ArtifactPane artifact={view.preview} onClose={() => view.setPreview(null)} />
          ) : view.showDetails ? (
            <DetailsInspector
              events={view.liveEvents}
              workers={view.workers}
              onClose={() => view.setShowDetails(false)}
            />
          ) : undefined
        }
        footer={footer}
        history={
          view.canLoadOlder && (
            <p className="conversation-notice">
              <button
                type="button"
                className="quiet-button"
                disabled={view.loadingOlder}
                onClick={() => {
                  view.prependHeightRef.current = view.scrollRef.current?.scrollHeight ?? null
                  view.loadOlder()
                }}
              >
                {view.loadingOlder
                  ? STRINGS.chat.history.loadingOlder
                  : STRINGS.chat.history.loadOlder}
              </button>
            </p>
          )
        }
        events={view.events}
        rows={view.rows}
        workers={view.workers}
        onOpenWorker={view.openWorker}
        onPreview={view.openArtifact}
        showJump={view.showJump}
        atLatest={view.atLatest}
        onJump={() => {
          view.returnToLatest()
          view.stickRef.current = true
          if (view.scrollRef.current !== null)
            view.scrollRef.current.scrollTop = view.scrollRef.current.scrollHeight
          view.setShowJump(false)
        }}
      />
      {view.inspectedWorker !== undefined && (
        <WorkerInspectorSheet
          worker={view.inspectedWorker}
          workers={view.workers}
          rootId={id}
          onOpenWorker={view.setWorkerInspectorId}
          onClose={() => view.setWorkerInspectorId(null)}
        />
      )}
    </>
  )
}
