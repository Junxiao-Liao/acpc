import type { ReactNode } from 'react'

import { ConversationFooter } from '../../features/conversation/ConversationFooter'
import { researchTakesText } from '../../features/conversation/research/researchRows'
import { useResearchChoice } from '../../features/conversation/research/useResearchChoice'
import { useConnectionLost } from '../../features/conversation/useConnectionLost'
import { getDraft } from '../../features/conversation/useDraft'
import type { StopTurn } from '../../features/conversation/useStopTurn'
import { STRINGS } from '../../strings'
import type { Conversation as Selection } from '../types'
import type { HostedConversation } from './useHostedConversationView'

const SECRET_MESSAGE_BYTES = 16 * 1024

const offlineText = (closed: boolean, offline: boolean): string | undefined =>
  !closed && offline ? STRINGS.chat.conversation.offline : undefined

export function HostedFooter({
  selection,
  hosted,
  control,
  starting,
  turn,
  focusDecisionId,
  onDecisionFocusConsumed,
}: {
  selection: Selection
  hosted: HostedConversation
  control: ReactNode
  starting: boolean
  turn: StopTurn | undefined
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const { view, draft, setDraft, turns, interactive } = hosted
  const { choice, sendWith } = useResearchChoice(hosted.canResearch)
  const running = interactive && turns.active !== null && researchTakesText(view.rows)
  const connectionLost = useConnectionLost(view.reconnecting)
  const hostOffline = selection.kind === 'work' && selection.offline === true
  const send = async (given?: string) => {
    const original = given ?? draft
    if (original.trim() === '') return false
    hosted.scroll.follow()
    const accepted = await sendWith((research) => view.send(original.trim(), research))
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
      offline={offlineText(view.closed, hostOffline || connectionLost)}
      composer={{
        draft,
        setDraft,
        onSend: send,
        sending: view.sending,
        disabled: view.closed,
        canSend: view.ready && !hostOffline && (interactive || turn === undefined),
        maxBytes: selection.kind === 'secret' ? SECRET_MESSAGE_BYTES : undefined,
        control,
        problem: view.notice ?? undefined,
        tone: selection.kind === 'secret' ? 'temporary' : 'usual',
        focusOnOpen: view.ready,
        research: choice,
        placeholder: starting
          ? STRINGS.home.placeholder
          : running
            ? STRINGS.research.addPlaceholder
            : undefined,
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
