import type { ReactNode } from 'react'

import { ConversationFooter } from '../../features/conversation/ConversationFooter'
import { useConnectionLost } from '../../features/conversation/useConnectionLost'
import { useStopTurn } from '../../features/conversation/useStopTurn'
import { STRINGS } from '../../strings'
import type { LocalConversationState } from './useLocalConversationView'

export function LocalFooter({
  view,
  active,
  busy,
  control,
  starting,
  focusDecisionId,
  onDecisionFocusConsumed,
}: {
  view: LocalConversationState
  active: boolean
  busy: boolean
  control: ReactNode
  starting: boolean
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const { actions, turns } = view
  const connectionLost = useConnectionLost(view.failed)
  const turn = useStopTurn(active ? turns.active : null, actions.cancelTurn)
  return (
    <ConversationFooter
      decisions={{
        ready: view.ready,
        approvals: view.approvals,
        forms: view.forms,
        decide: actions.decidePermission,
        questions: view.questions,
        warnAboutSecrets: false,
        focusDecisionId,
        onFocusConsumed: onDecisionFocusConsumed,
      }}
      waiting={active ? turns.waiting : []}
      withdraw={actions.cancelTurn}
      offline={connectionLost ? STRINGS.works.localConversation.reconnecting : undefined}
      composer={{
        draft: view.draft,
        setDraft: view.setDraft,
        onSend: (text) => {
          view.scroll.follow()
          return actions.send(text)
        },
        sending: actions.sending,
        canSend: view.ready && !busy,
        control,
        problem: view.notice === '' ? undefined : view.notice,
        focusOnOpen: starting,
        placeholder: starting ? STRINGS.home.placeholder : undefined,
        turn,
        commands: {
          session: view.slashState.commands,
          harness: view.slashState.harness,
          builtin: view.builtinCommands,
          onBuiltin: view.handleBuiltinCommand,
        },
        searchFiles: active ? view.searchSessionFiles : undefined,
      }}
    />
  )
}
