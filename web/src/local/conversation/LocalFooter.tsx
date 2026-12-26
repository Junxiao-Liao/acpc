import type { ReactNode } from 'react'

import { ConversationFooter } from '../../features/conversation/ConversationFooter'
import { researchTakesText } from '../../features/conversation/research/researchRows'
import { useResearchChoice } from '../../features/conversation/research/useResearchChoice'
import { useConnectionLost } from '../../features/conversation/useConnectionLost'
import type { StopTurn } from '../../features/conversation/useStopTurn'
import { STRINGS } from '../../strings'
import type { LocalConversationState } from './useLocalConversationView'

export function LocalFooter({
  view,
  active,
  busy,
  control,
  starting,
  turn,
  focusDecisionId,
  onDecisionFocusConsumed,
}: {
  view: LocalConversationState
  active: boolean
  busy: boolean
  control: ReactNode
  starting: boolean
  turn: StopTurn | undefined
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const { actions, turns } = view
  const { storageProblem } = view
  const connectionLost = useConnectionLost(view.failed)
  const { choice, sendWith } = useResearchChoice(true)
  const running = active && turns.active !== null && researchTakesText(view.rows)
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
      offline={
        connectionLost
          ? STRINGS.works.localConversation.reconnecting
          : storageProblem !== null
            ? STRINGS.works.localConversation.notSavedNow(storageProblem)
            : undefined
      }
      composer={{
        draft: view.draft,
        setDraft: view.setDraft,
        onSend: (text) => {
          view.scroll.follow()
          return sendWith((research) => actions.send(text, research))
        },
        sending: actions.sending,
        canSend: view.ready && !busy,
        control,
        problem: view.notice === '' ? undefined : view.notice,
        focusOnOpen: view.ready && view.decisionsKnown,
        research: choice,
        placeholder: starting
          ? STRINGS.home.placeholder
          : running
            ? STRINGS.research.addPlaceholder
            : undefined,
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
