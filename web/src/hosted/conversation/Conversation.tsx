import { ConversationShell } from '../../features/conversation/ConversationShell'
import { DetailsInspector } from '../../features/conversation/DetailsInspector'
import { Markdown } from '../../features/conversation/Markdown'
import { WorkerInspectorSheet } from '../../features/conversation/WorkerInspectorSheet'
import { STRINGS } from '../../strings'
import { ArtifactPane } from '../artifacts/ArtifactPane'
import type { Conversation as Selection } from '../types'
import { ConversationActions, ConversationAttention } from './ConversationChrome'
import { ConversationFooter } from './ConversationFooter'
import { ConversationModelControl } from './ConversationModelControl'
import { useHostedConversationView } from './useHostedConversationView'

function destinationLabel(selection: Selection): string {
  if (selection.kind === 'cloud') return STRINGS.chat.conversation.savedOnHost
  if (selection.kind === 'secret') return STRINGS.chat.conversation.secretMemoryOnly
  return selection.origin === 'local'
    ? STRINGS.chat.conversation.localOnThisDevice
    : STRINGS.chat.conversation.liveWork
}

function conversationInspector(
  hosted: ReturnType<typeof useHostedConversationView>,
  closed: boolean,
) {
  if (closed) return undefined
  if (hosted.preview !== null)
    return <ArtifactPane artifact={hosted.preview} onClose={() => hosted.setPreview(null)} />
  if (hosted.showDetails)
    return (
      <DetailsInspector
        events={hosted.view.liveEvents}
        workers={hosted.workers}
        onClose={() => hosted.setShowDetails(false)}
      />
    )
  return undefined
}

function provisionalPreview(
  preview: ReturnType<typeof useHostedConversationView>['view']['preview'],
) {
  if (preview === null || preview.status === 'idle' || preview.status === 'saved') return undefined
  return (
    <section
      className="provisional-preview"
      aria-label={STRINGS.chat.conversation.unsavedReplyPreview}
    >
      <div className="row-meta">
        {STRINGS.chat.conversation.unsavedPrefix}{' '}
        {STRINGS.chat.conversation.attemptStatus(preview.status)}
      </div>
      {typeof preview.text === 'string' && preview.text !== '' && (
        <Markdown source={preview.text} />
      )}
    </section>
  )
}

export function Conversation({
  selection,
  onClosed,
  attentionCount = 0,
  focusDecisionId = null,
  onDecisionFocusConsumed,
}: {
  selection: Selection
  onClosed: (id: string) => void
  attentionCount?: number
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const hosted = useHostedConversationView(selection, onClosed)
  const view = hosted.view
  const modelControl =
    hosted.canControlSession && !view.closed ? (
      <ConversationModelControl hosted={hosted} view={view} />
    ) : undefined
  const attention = (
    <ConversationAttention
      selection={selection}
      hosted={hosted}
      view={view}
      attentionCount={attentionCount}
    />
  )
  const actions = <ConversationActions selection={selection} hosted={hosted} view={view} />
  const footer = (
    <ConversationFooter
      selection={selection}
      hosted={hosted}
      view={view}
      modelControl={modelControl}
      focusDecisionId={focusDecisionId}
      onDecisionFocusConsumed={onDecisionFocusConsumed}
    />
  )

  return (
    <>
      <ConversationShell
        title={selection.title}
        label={destinationLabel(selection)}
        attention={attention}
        actions={actions}
        scrollRef={hosted.scrollRef}
        onScroll={hosted.onScroll}
        inspector={conversationInspector(hosted, view.closed)}
        footer={footer}
        history={
          view.canLoadOlder && (
            <div className="history-more">
              <button
                type="button"
                className="quiet-button"
                disabled={view.loadingOlder}
                onClick={() => {
                  hosted.prependHeightRef.current = hosted.scrollRef.current?.scrollHeight ?? null
                  view.loadOlder()
                }}
              >
                {STRINGS.chat.history.loadOlder}
              </button>
            </div>
          )
        }
        events={view.events}
        rows={view.rows}
        workers={hosted.workers}
        onOpenWorker={hosted.openWorker}
        onPreview={hosted.openArtifact}
        afterTranscript={provisionalPreview(view.preview)}
        showJump={hosted.showJump}
        atLatest={view.atLatest}
        onJump={() => {
          view.returnToLatest()
          hosted.stickRef.current = true
          if (hosted.scrollRef.current !== null)
            hosted.scrollRef.current.scrollTop = hosted.scrollRef.current.scrollHeight
          hosted.setShowJump(false)
        }}
      />
      {hosted.inspectedWorker !== undefined && (
        <WorkerInspectorSheet
          worker={hosted.inspectedWorker}
          workers={hosted.workers}
          rootId={selection.id}
          onOpenWorker={hosted.setWorkerInspectorId}
          onClose={() => hosted.setWorkerInspectorId(null)}
        />
      )}
    </>
  )
}
