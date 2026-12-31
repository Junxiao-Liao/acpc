import type { ReactNode } from 'react'
import { useTaskChoices } from '../../features/conversation/boards/useTaskChoices'
import { ConversationFooter } from '../../features/conversation/ConversationFooter'
import { composerPlaceholder } from '../../features/conversation/composer/composerPlaceholder'
import { useConnectionLost } from '../../features/conversation/useConnectionLost'
import type { StopTurn } from '../../features/conversation/useStopTurn'
import { STRINGS } from '../../strings'
import type { LocalConversationState } from './useLocalConversationView'

export function LocalFooter({
  view,
  active,
  busy,
  canSwarm,
  control,
  starting,
  turn,
  focusDecisionId,
  onDecisionFocusConsumed,
}: {
  view: LocalConversationState
  active: boolean
  busy: boolean
  canSwarm: boolean
  control: ReactNode
  starting: boolean
  turn: StopTurn | undefined
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const { actions, turns } = view
  const { storageProblem } = view
  const connectionLost = useConnectionLost(view.failed)
  const { research, swarm, sendWith } = useTaskChoices({ research: true, swarm: canSwarm })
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
        onSend: (given) => view.sendDraft(given, (text) => sendWith(text, actions.send)),
        sending: actions.sending,
        canSend: view.ready && !busy,
        control,
        problem: view.notice === '' ? undefined : view.notice,
        focusOnOpen: view.ready && view.decisionsKnown,
        research,
        swarm,
        placeholder: composerPlaceholder({
          starting,
          turn: active ? turn : undefined,
          rows: view.rows,
          controls: view.controlsState.controls,
        }),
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
