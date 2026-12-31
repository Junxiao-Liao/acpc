import type { ReactNode } from 'react'
import { useTaskChoices } from '../../features/conversation/boards/useTaskChoices'
import { ConversationFooter } from '../../features/conversation/ConversationFooter'
import { composerPlaceholder } from '../../features/conversation/composer/composerPlaceholder'
import { useConnectionLost } from '../../features/conversation/useConnectionLost'
import type { StopTurn } from '../../features/conversation/useStopTurn'
import { STRINGS } from '../../strings'
import type { Conversation as Selection } from '../types'
import type { HostedConversation } from './useHostedConversationView'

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
  const { view, draft, setDraft, sendDraft, turns, interactive } = hosted
  const { research, swarm, sendWith } = useTaskChoices({
    research: hosted.canResearch,
    swarm: hosted.canSwarm,
  })
  const connectionLost = useConnectionLost(view.reconnecting)
  const hostOffline = selection.kind === 'work' && selection.offline === true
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
        onSend: (given) => sendDraft(given, (text) => sendWith(text.trim(), view.send)),
        sending: view.sending,
        disabled: view.closed,
        canSend: view.ready && !hostOffline && (interactive || turn === undefined),
        control,
        problem: view.notice ?? undefined,
        tone: selection.kind === 'secret' ? 'temporary' : 'usual',
        focusOnOpen: view.ready,
        research,
        swarm,
        placeholder: composerPlaceholder({
          starting,
          turn: interactive ? turn : undefined,
          rows: view.rows,
          controls: hosted.effectiveControls,
        }),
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
