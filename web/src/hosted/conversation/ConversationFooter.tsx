import type { ReactNode } from 'react'

import { Composer } from '../../features/conversation/composer/Composer'
import { QueuedMessages } from '../../features/conversation/transcript/TurnStatus'
import { getDraft } from '../../features/conversation/useDraft'
import { useStopTurn } from '../../features/conversation/useStopTurn'
import { DecisionDock } from '../../features/decisions/DecisionDock'
import { STRINGS } from '../../strings'
import type { Conversation as Selection } from '../types'
import { PermissionPrompt } from './PermissionPrompt'
import { SecretFormPrompt } from './SecretFormPrompt'
import type { useHostedConversationView } from './useHostedConversationView'

type HostedConversation = ReturnType<typeof useHostedConversationView>

export function ConversationFooter({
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
  const { view } = hosted
  const turn = useStopTurn(hosted.interactive ? hosted.turns.active : null, view.stopTurn)
  return (
    <>
      <DecisionDock
        items={[
          ...hosted.forms.map((form) => ({
            id: form.id,
            title: form.message,
            body: (
              <SecretFormPrompt
                chatId={selection.id}
                pending={form}
                kind={selection.kind === 'work' ? 'work' : 'secret'}
                key={form.id}
              />
            ),
          })),
          ...hosted.approvals.map((card) => ({
            id: card.id,
            title: card.title,
            origin: card.origin,
            body: <PermissionPrompt key={card.id} card={card} decide={view.decidePermission} />,
          })),
        ]}
        focusDecisionId={focusDecisionId}
        onFocusConsumed={onDecisionFocusConsumed}
      />
      {hosted.interactive && <QueuedMessages count={hosted.turns.waiting} />}
      <Composer
        draft={hosted.draft}
        setDraft={hosted.setDraft}
        control={control}
        note={view.notice ?? undefined}
        tone={selection.kind === 'secret' ? 'temporary' : 'usual'}
        focusOnOpen={starting}
        placeholder={starting ? STRINGS.home.placeholder : undefined}
        turn={turn}
        slashCommands={hosted.slashState.commands}
        harnessSlug={hosted.slashState.harness}
        builtinCommands={hosted.builtinCommands}
        onBuiltinCommand={hosted.handleBuiltinCommand}
        searchFiles={hosted.canSearchFiles ? hosted.searchSessionFiles : undefined}
        sending={view.sending}
        disabled={view.closed || !view.ready}
        onSend={async (textOverride) => {
          const original = textOverride ?? hosted.draft
          const text = original.trim()
          if (text === '') return false
          hosted.sentRef.current = true
          const accepted = await view.send(text)
          if (accepted && getDraft(hosted.draftId) === original) hosted.setDraft('')
          else hosted.sentRef.current = false
          return accepted
        }}
      />
    </>
  )
}
