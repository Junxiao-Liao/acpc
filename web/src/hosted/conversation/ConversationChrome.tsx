import { STRINGS } from '../../strings'
import { CloudEffortControl } from '../controls/CloudEffortControl'
import { CloudTargetControl } from '../controls/CloudTargetControl'
import type { Conversation as Selection } from '../types'
import { UsageBadge } from './UsageBadge'
import type { useHostedConversationView } from './useHostedConversationView'

type HostedConversation = ReturnType<typeof useHostedConversationView>

type ConversationChromeProps = {
  selection: Selection
  hosted: HostedConversation
  view: HostedConversation['view']
}

export function ConversationAttention({
  selection,
  view,
  attentionCount,
}: ConversationChromeProps & { attentionCount: number }) {
  return (
    <>
      {selection.kind === 'work' && (
        <span className="work-chip">
          {selection.origin === 'local'
            ? STRINGS.chat.conversation.remoteLocalWork
            : STRINGS.chat.conversation.hostedWork}
          {selection.harness ? STRINGS.common.separators.middleDotSuffix(selection.harness) : ''}
        </span>
      )}
      {attentionCount > 0 && (
        <span className="nav-badge">
          {STRINGS.chat.conversation.needsAttention(attentionCount)}
        </span>
      )}
      <UsageBadge events={view.liveEvents} logicalId={selection.id} />
    </>
  )
}

export function ConversationActions({ selection, hosted, view }: ConversationChromeProps) {
  return (
    <>
      {hosted.canSwitch && !view.closed && (
        <button
          type="button"
          className="quiet-button"
          onClick={() => hosted.setShowSwitch((value) => !value)}
        >
          {STRINGS.works.localConversation.switchHarness}
        </button>
      )}
      {!view.closed && (
        <button
          type="button"
          className="quiet-button"
          onClick={() => hosted.setShowDetails((value) => !value)}
        >
          {STRINGS.works.localConversation.details}
        </button>
      )}
      {selection.kind === 'cloud' && !view.closed && (
        <>
          <CloudTargetControl
            chatId={selection.id}
            idle={
              !view.sending &&
              !hosted.activeTurn &&
              (view.preview === null ||
                ['idle', 'saved', 'failed', 'unknown'].includes(view.preview.status))
            }
            onSwitch={view.switchCloudTarget}
          />
          <CloudEffortControl chatId={selection.id} refreshKey={view.sending} />
        </>
      )}
      {selection.kind === 'secret' && (
        <>
          <span className="memory-chip">
            {hosted.expiresAt !== null
              ? STRINGS.chat.conversation.memoryOnlyExpiry(
                  new Date(hosted.expiresAt).toLocaleTimeString([], {
                    hour: '2-digit',
                    minute: '2-digit',
                  }),
                )
              : STRINGS.chat.conversation.memoryOnly}
          </span>
          <button
            type="button"
            className="quiet-button"
            onClick={() => void view.closeChat()}
            disabled={view.closing}
          >
            {STRINGS.chat.conversation.closeSecretChat}
          </button>
          <span className="menu-note">{STRINGS.chat.conversation.closeSecretNotice}</span>
        </>
      )}
      {selection.kind === 'work' && (
        <>
          <button
            type="button"
            className="quiet-button"
            onClick={() => void view.closeChat()}
            disabled={view.closing}
          >
            {STRINGS.chat.conversation.detachWork}
          </button>
          <span className="menu-note">
            {selection.origin === 'local'
              ? STRINGS.chat.conversation.detachNotice
              : STRINGS.chat.conversation.closeHostedWorkNotice}
          </span>
        </>
      )}
    </>
  )
}
