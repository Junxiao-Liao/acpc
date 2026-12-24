import type { ReactNode } from 'react'
import { CrewStrip } from '../../features/conversation/CrewStrip'
import { Composer } from '../../features/conversation/composer/Composer'
import { getDraft } from '../../features/conversation/useDraft'
import { DecisionDock } from '../../features/decisions/DecisionDock'
import { STRINGS } from '../../strings'
import { SecretTurnControls } from '../controls/SecretTurnControls'
import type { Conversation as Selection } from '../types'
import { PermissionPrompt } from './PermissionPrompt'
import { SecretFormPrompt } from './SecretFormPrompt'
import type { useHostedConversationView } from './useHostedConversationView'

type HostedConversation = ReturnType<typeof useHostedConversationView>

type ConversationFooterProps = {
  selection: Selection
  hosted: HostedConversation
  view: HostedConversation['view']
  modelControl: ReactNode
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}

export function ConversationFooter({
  selection,
  hosted,
  view,
  modelControl,
  focusDecisionId,
  onDecisionFocusConsumed,
}: ConversationFooterProps) {
  return (
    <>
      {hosted.showSwitch && hosted.canSwitch && !view.closed && (
        <section
          className="create-panel"
          aria-label={STRINGS.works.localConversation.switchHarness}
        >
          <form className="create-form" onSubmit={(event) => void hosted.submitSwitch(event)}>
            <label htmlFor="switch-harness-name">{STRINGS.chat.conversation.targetHarness}</label>
            <input
              id="switch-harness-name"
              type="text"
              maxLength={120}
              value={hosted.targetHarness}
              placeholder={STRINGS.chat.conversation.targetHarnessPlaceholder}
              onChange={(event) => hosted.setTargetHarness(event.currentTarget.value)}
              required
            />
            <button type="submit">{STRINGS.works.localConversation.switchHarness}</button>
          </form>
        </section>
      )}
      <DecisionDock
        items={[
          ...hosted.forms.map((form) => ({
            id: form.id,
            title: form.message,
            origin:
              selection.kind === 'secret'
                ? STRINGS.chat.conversation.secretChat
                : STRINGS.chat.conversation.work,
            scope: selection.title,
            details: STRINGS.chat.forms.typedFormInput,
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
            origin:
              card.origin ??
              (selection.kind === 'work'
                ? selection.origin === 'local'
                  ? STRINGS.chat.conversation.localWork
                  : STRINGS.chat.conversation.hostedWork
                : STRINGS.chat.conversation.secretChat),
            scope: selection.title,
            details: STRINGS.chat.permission.permissionRequest,
            body: <PermissionPrompt key={card.id} card={card} decide={view.decidePermission} />,
          })),
        ]}
        focusDecisionId={focusDecisionId}
        onFocusConsumed={onDecisionFocusConsumed}
      />
      {hosted.interactive && <SecretTurnControls turns={hosted.turns} stop={view.stopTurn} />}
      {view.earlierHistoryUnavailable && (
        <p className="conversation-notice">{STRINGS.chat.conversation.earlierHistoryUnavailable}</p>
      )}
      {view.notice !== null && (
        <p role="status" className="conversation-notice">
          {view.notice}
        </p>
      )}
      <CrewStrip rows={hosted.workerRows} onOpenWorker={hosted.openWorker} />
      <Composer
        draft={hosted.draft}
        setDraft={hosted.setDraft}
        control={modelControl}
        slashCommands={hosted.slashState.commands}
        harnessSlug={hosted.slashState.harness}
        builtinCommands={hosted.builtinCommands}
        onBuiltinCommand={hosted.handleBuiltinCommand}
        searchFiles={hosted.canSearchFiles ? hosted.searchSessionFiles : undefined}
        sending={view.sending}
        disabled={view.closed || !view.ready}
        placeholder={STRINGS.works.localConversation.messagePlaceholder}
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
