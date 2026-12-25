import type { ReactNode } from 'react'

import { ConversationFooter } from '../../features/conversation/ConversationFooter'
import { useConnectionLost } from '../../features/conversation/useConnectionLost'
import { getDraft } from '../../features/conversation/useDraft'
import { useStopTurn } from '../../features/conversation/useStopTurn'
import { STRINGS } from '../../strings'
import type { Conversation as Selection } from '../types'
import type { HostedConversation } from './useHostedConversationView'

const SECRET_MESSAGE_BYTES = 16 * 1024

export function HostedFooter({
  selection,
  hosted,
  control,
  starting,
  focusDecisionId,
  onDecisionFocusConsumed,
}: {
  selection: Selection
  hosted: HostedConversation
  control: ReactNode
  starting: boolean
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const { view, draft, setDraft, turns, interactive } = hosted
  const turn = useStopTurn(interactive ? turns.active : null, view.stopTurn)
  const connectionLost = useConnectionLost(view.reconnecting)
  const hostOffline = selection.kind === 'work' && selection.offline === true
  const offline =
    !view.closed && (hostOffline || connectionLost) ? STRINGS.chat.conversation.offline : undefined
  const send = async (given?: string) => {
    const original = given ?? draft
    if (original.trim() === '') return false
    hosted.scroll.follow()
    const accepted = await view.send(original.trim())
    if (accepted && getDraft(hosted.conversationKey) === original) setDraft('')
    return accepted
  }
  return (
    <ConversationFooter
      decisions={{
        ready: view.ready,
        approvals: hosted.approvals,
        forms: hosted.forms,
        decide: view.decidePermission,
        questions: hosted.questions,
        warnAboutSecrets: true,
        focusDecisionId,
        onFocusConsumed: onDecisionFocusConsumed,
      }}
      waiting={interactive ? turns.waiting : []}
      withdraw={view.withdrawMessage}
      offline={offline}
      composer={{
        draft,
        setDraft,
        onSend: send,
        sending: view.sending,
        disabled: view.closed,
        canSend: view.ready && !hostOffline,
        maxBytes: selection.kind === 'secret' ? SECRET_MESSAGE_BYTES : undefined,
        control,
        problem: view.notice ?? undefined,
        tone: selection.kind === 'secret' ? 'temporary' : 'usual',
        focusOnOpen: starting,
        placeholder: starting ? STRINGS.home.placeholder : undefined,
        turn,
        commands: {
          session: hosted.slashState.commands,
          harness: hosted.slashState.harness,
          builtin: hosted.builtinCommands,
          onBuiltin: hosted.handleBuiltinCommand,
        },
        searchFiles: hosted.canSearchFiles ? hosted.searchSessionFiles : undefined,
      }}
    />
  )
}
