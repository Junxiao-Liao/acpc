import type { ReactNode } from 'react'

import { Composer } from '../../features/conversation/composer/Composer'
import { QueuedMessages } from '../../features/conversation/transcript/TurnStatus'
import { useStopTurn } from '../../features/conversation/useStopTurn'
import { DecisionDock } from '../../features/decisions/DecisionDock'
import { PermissionPrompt } from '../../hosted/conversation/PermissionPrompt'
import { STRINGS } from '../../strings'
import { LocalFormPrompt } from './LocalFormPrompt'
import type { useLocalConversationView } from './useLocalConversationView'

type LocalConversation = ReturnType<typeof useLocalConversationView>

export function LocalConversationFooter({
  id,
  view,
  active,
  busy,
  control,
  starting,
  focusDecisionId,
  onDecisionFocusConsumed,
}: {
  id: string
  view: LocalConversation
  active: boolean
  busy: boolean
  control: ReactNode
  starting: boolean
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const turn = useStopTurn(active ? view.turns.active : null, view.actions.stopTurn)
  const problem = view.failed ? STRINGS.works.localConversation.reconnecting : view.notice
  return (
    <>
      <DecisionDock
        items={[
          ...view.forms.map((form) => ({
            id: form.id,
            title: form.message,
            body: <LocalFormPrompt sessionId={id} pending={form} key={form.id} />,
          })),
          ...view.approvals.map((card) => ({
            id: card.id,
            title: card.title,
            origin: card.origin,
            body: (
              <PermissionPrompt key={card.id} card={card} decide={view.actions.decidePermission} />
            ),
          })),
        ]}
        focusDecisionId={focusDecisionId}
        onFocusConsumed={onDecisionFocusConsumed}
      />
      {active && <QueuedMessages count={view.turns.waiting} />}
      <Composer
        draft={view.draft}
        setDraft={view.setDraft}
        control={control}
        note={problem === '' ? undefined : problem}
        focusOnOpen={starting}
        placeholder={starting ? STRINGS.home.placeholder : undefined}
        turn={turn}
        slashCommands={view.slashState.commands}
        harnessSlug={view.slashState.harness}
        builtinCommands={view.builtinCommands}
        onBuiltinCommand={view.handleBuiltinCommand}
        searchFiles={active ? view.searchSessionFiles : undefined}
        sending={view.actions.sending}
        disabled={busy}
        onSend={(textOverride) => {
          view.stickRef.current = true
          return view.actions.send(textOverride)
        }}
      />
    </>
  )
}
