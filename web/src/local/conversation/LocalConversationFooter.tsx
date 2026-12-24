import type { ReactNode } from 'react'
import { CrewStrip } from '../../features/conversation/CrewStrip'
import { Composer } from '../../features/conversation/composer/Composer'
import { DecisionDock } from '../../features/decisions/DecisionDock'
import { SecretTurnControls } from '../../hosted/controls/SecretTurnControls'
import { PermissionPrompt } from '../../hosted/conversation/PermissionPrompt'
import { STRINGS } from '../../strings'
import { LocalFormPrompt } from './LocalFormPrompt'
import type { useLocalConversationView } from './useLocalConversationView'

type LocalConversation = ReturnType<typeof useLocalConversationView>

type LocalConversationFooterProps = {
  id: string
  title: string | undefined
  view: LocalConversation
  active: boolean
  busy: boolean
  modelControl: ReactNode
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}

export function LocalConversationFooter({
  id,
  title,
  view,
  active,
  busy,
  modelControl,
  focusDecisionId,
  onDecisionFocusConsumed,
}: LocalConversationFooterProps) {
  return (
    <>
      {view.showBridge && active && (
        <section
          className="create-panel"
          aria-label={STRINGS.works.localConversation.connectRemoteBridge}
        >
          <form
            className="create-form"
            onSubmit={(event) => void view.actions.connectBridge(event)}
          >
            <label htmlFor="bridge-host">
              {STRINGS.works.localConversation.hostedServerOrigin}
            </label>
            <input
              id="bridge-host"
              type="url"
              value={view.bridgeHost}
              placeholder={STRINGS.works.localConversation.hostedServerOriginPlaceholder}
              onChange={(event) => view.setBridgeHost(event.currentTarget.value)}
              required
            />
            <label htmlFor="bridge-token">{STRINGS.works.localConversation.nativeJwt}</label>
            <input
              id="bridge-token"
              type="password"
              value={view.bridgeToken}
              onChange={(event) => view.setBridgeToken(event.currentTarget.value)}
              required
            />
            <button type="submit" disabled={view.actions.actionBusy}>
              {STRINGS.works.localConversation.attachLiveWork}
            </button>
          </form>
        </section>
      )}
      <DecisionDock
        items={[
          ...view.forms.map((form) => ({
            id: form.id,
            title: form.message,
            origin: STRINGS.works.localConversation.localOnThisDevice,
            scope: title ?? id.slice(0, 8),
            details: STRINGS.works.localConversation.typedFormInput,
            body: <LocalFormPrompt sessionId={id} pending={form} key={form.id} />,
          })),
          ...view.approvals.map((card) => ({
            id: card.id,
            title: card.title,
            origin: card.origin ?? STRINGS.works.localConversation.localOnThisDevice,
            scope: title ?? id.slice(0, 8),
            details: STRINGS.works.localConversation.permissionRequest,
            body: (
              <PermissionPrompt key={card.id} card={card} decide={view.actions.decidePermission} />
            ),
          })),
        ]}
        focusDecisionId={focusDecisionId}
        onFocusConsumed={onDecisionFocusConsumed}
      />
      {active && <SecretTurnControls turns={view.turns} stop={view.actions.stopTurn} />}
      {view.failed && (
        <p role="status" className="conversation-notice">
          {STRINGS.works.localConversation.reconnecting}
        </p>
      )}
      {view.notice !== '' && (
        <p role="status" className="conversation-notice">
          {view.notice}
        </p>
      )}
      <CrewStrip rows={view.workerRows} onOpenWorker={view.openWorker} />
      <Composer
        draft={view.draft}
        setDraft={view.setDraft}
        control={modelControl}
        slashCommands={view.slashState.commands}
        harnessSlug={view.slashState.harness}
        builtinCommands={view.builtinCommands}
        onBuiltinCommand={view.handleBuiltinCommand}
        searchFiles={active ? view.searchSessionFiles : undefined}
        sending={view.actions.sending}
        disabled={busy}
        placeholder={
          active
            ? STRINGS.works.localConversation.messagePlaceholder
            : STRINGS.works.localConversation.resumePlaceholder
        }
        onSend={(textOverride) => {
          view.stickRef.current = true
          return view.actions.send(textOverride)
        }}
      />
    </>
  )
}
