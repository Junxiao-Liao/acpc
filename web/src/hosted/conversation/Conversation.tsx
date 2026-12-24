import { ArtifactPane } from '../artifacts/ArtifactPane'
import { ConversationModelControl } from './ConversationModelControl'
import { ConversationFooter } from './ConversationFooter'
import { ConversationActions, ConversationAttention } from './ConversationChrome'
import type { Conversation as Selection } from '../types'
import { useHostedConversationView } from './useHostedConversationView'
import { ConversationShell } from '../../features/conversation/ConversationShell'
import { DetailsInspector } from '../../features/conversation/DetailsInspector'
import { Markdown } from '../../features/conversation/Markdown'
import { WorkerInspectorSheet } from '../../features/conversation/WorkerInspectorSheet'
import { STRINGS } from '../../strings'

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

  const modelControl = hosted.canControlSession && !view.closed ? (
    <ConversationModelControl hosted={hosted} view={view} />
  ) : undefined

  const label = selection.kind === 'cloud'
    ? STRINGS.chat.conversation.savedOnHost
    : selection.kind === 'secret'
      ? STRINGS.chat.conversation.secretMemoryOnly
      : selection.origin === 'local'
        ? STRINGS.chat.conversation.localOnThisDevice
        : STRINGS.chat.conversation.liveWork
  const attention = <ConversationAttention selection={selection} hosted={hosted} view={view} attentionCount={attentionCount} />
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
        label={label}
        attention={attention}
        actions={actions}
        scrollRef={hosted.scrollRef}
        onScroll={hosted.onScroll}
        inspector={
          !view.closed && hosted.preview !== null ? (
            <ArtifactPane artifact={hosted.preview} onClose={() => hosted.setPreview(null)} />
          ) : hosted.showDetails && !view.closed ? (
            <DetailsInspector events={view.liveEvents} workers={hosted.workers} onClose={() => hosted.setShowDetails(false)} />
          ) : undefined
        }
        footer={footer}
        history={view.canLoadOlder && (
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
        )}
        events={view.events}
        rows={view.rows}
        workers={hosted.workers}
        onOpenWorker={hosted.openWorker}
        onPreview={hosted.openArtifact}
        afterTranscript={view.preview !== null && view.preview.status !== 'idle' && view.preview.status !== 'saved' && (
          <section className="provisional-preview" aria-label={STRINGS.chat.conversation.unsavedReplyPreview}>
            <div className="row-meta">
              {STRINGS.chat.conversation.unsavedPrefix} {STRINGS.chat.conversation.attemptStatus(view.preview.status)}
            </div>
            {typeof view.preview.text === 'string' && view.preview.text !== '' && <Markdown source={view.preview.text} />}
          </section>
        )}
        showJump={hosted.showJump}
        atLatest={view.atLatest}
        onJump={() => {
          view.returnToLatest()
          hosted.stickRef.current = true
          if (hosted.scrollRef.current !== null) hosted.scrollRef.current.scrollTop = hosted.scrollRef.current.scrollHeight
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
