import { ArtifactPane } from '../hosted/artifacts/ArtifactPane'
import { ModelSearchControl } from '../hosted/controls/ModelSearchControl'
import { PermissionPrompt } from '../hosted/conversation/PermissionPrompt'
import { SecretTurnControls } from '../hosted/controls/SecretTurnControls'
import { UsageBadge } from '../hosted/conversation/UsageBadge'
import { Composer } from '../features/conversation/composer/Composer'
import { ConversationShell } from '../features/conversation/ConversationShell'
import { DetailsInspector } from '../features/conversation/DetailsInspector'
import { DecisionDock } from '../features/decisions/DecisionDock'
import { CrewStrip } from '../features/conversation/CrewStrip'
import { WorkerInspectorSheet } from '../features/conversation/WorkerInspectorSheet'
import type { Harness } from './api'
import { LocalFormPrompt } from './conversation/LocalFormPrompt'
import { useLocalConversationView } from './conversation/useLocalConversationView'
import { STRINGS } from '../strings'

type Props = {
  id: string
  title?: string
  harnessSlug?: string
  active: boolean
  busy: boolean
  harnesses: Harness[]
  onResume: () => Promise<boolean>
  onRelease: () => void
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}

export function LocalConversation({ id, title, harnessSlug, active, busy, harnesses, onResume, onRelease, focusDecisionId = null, onDecisionFocusConsumed }: Props) {
  const view = useLocalConversationView({ id, active, busy, harnessSlug, harnesses, onResume })
  const modelControl = active ? (
    <div className="inline-control">
      <select
        className="quiet-button mode-select"
        aria-label={STRINGS.works.localConversation.executionMode}
        value={view.controlModeOptions.some((option) => option.value === view.currentMode) ? view.currentMode : (view.controlModeOptions[0]?.value ?? '')}
        disabled={view.actions.actionBusy || busy || view.controlsState.busy}
        onChange={(event) => void view.controlsState.selectMode(event.currentTarget.value)}
      >
        {view.controlModeOptions.map((option) => (
          <option key={option.value} value={option.value}>
            {STRINGS.chat.conversation.modeLabel(option.name)}
          </option>
        ))}
      </select>
      <ModelSearchControl
        currentModel={view.liveControls.model ?? view.controlsState.controls?.current_model}
        currentEffort={view.liveControls.effort ?? (view.controlEffortOptions.length === 0 && view.liveControls.effortOptions !== undefined ? undefined : view.thoughtControl.current)}
        effortOptions={view.controlEffortOptions}
        disabled={view.actions.actionBusy || busy || view.controlsState.busy}
        search={view.controlsState.searchModels}
        onSelect={view.controlsState.selectModel}
        onEffortSelect={view.controlsState.selectEffort}
        openSignal={view.modelControlSignal}
      />
    </div>
  ) : undefined

  const attention = (
    <>
      {view.bridged && <span className="work-chip">{STRINGS.works.localConversation.bridgeLive}</span>}
      <UsageBadge events={view.liveEvents} logicalId={id} />
    </>
  )
  const actions = (
    <>
      {active && harnesses.length > 1 && (
        <>
          <select
            aria-label={STRINGS.works.localConversation.switchHarness}
            value={view.switchTarget}
            disabled={view.actions.actionBusy || busy}
            onChange={(event) => view.setSwitchTarget(event.currentTarget.value)}
          >
            <option value="">{STRINGS.works.localConversation.switchHarnessEllipsis}</option>
            {harnesses.map((item) => (
              <option key={item.id} value={item.id}>
                {item.id}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="quiet-button"
            disabled={view.actions.actionBusy || busy || view.switchTarget === ''}
            onClick={() => void view.actions.switchHarness()}
          >
            {STRINGS.works.localConversation.switch}
          </button>
        </>
      )}
      <button type="button" className="quiet-button" onClick={() => view.setShowDetails((value) => !value)}>
        {STRINGS.works.localConversation.details}
      </button>
      {active &&
        (view.bridged ? (
          <button
            type="button"
            className="quiet-button"
            disabled={view.actions.actionBusy || busy}
            onClick={() => void view.actions.disconnectBridge()}
          >
            {STRINGS.works.localConversation.disconnectBridge}
          </button>
        ) : (
          <button
            type="button"
            className="quiet-button"
            disabled={view.actions.actionBusy || busy}
            onClick={() => view.setShowBridge((value) => !value)}
          >
            {STRINGS.works.localConversation.remoteBridge}
          </button>
        ))}
      {active ? (
        <button type="button" className="quiet-button" disabled={busy} onClick={onRelease}>
          {STRINGS.works.localConversation.stopSession}
        </button>
      ) : (
        <button type="button" className="quiet-button" disabled={busy} onClick={onResume}>
          {STRINGS.works.localConversation.connect}
        </button>
      )}
    </>
  )
  const footer = (
    <>
      {view.showBridge && active && (
        <section className="create-panel" aria-label={STRINGS.works.localConversation.connectRemoteBridge}>
          <form className="create-form" onSubmit={(event) => void view.actions.connectBridge(event)}>
            <label htmlFor="bridge-host">{STRINGS.works.localConversation.hostedServerOrigin}</label>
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
            body: <PermissionPrompt key={card.id} card={card} decide={view.actions.decidePermission} />,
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
        placeholder={active ? STRINGS.works.localConversation.messagePlaceholder : STRINGS.works.localConversation.resumePlaceholder}
        onSend={(textOverride) => {
          view.stickRef.current = true
          return view.actions.send(textOverride)
        }}
      />
    </>
  )

  return (
    <>
      <ConversationShell
        title={title ?? id.slice(0, 8)}
        label={STRINGS.works.localConversation.localOnThisDevice}
        attention={attention}
        actions={actions}
        scrollRef={view.scrollRef}
        onScroll={view.saveScroll}
        inspector={
          view.preview !== null ? (
            <ArtifactPane artifact={view.preview} onClose={() => view.setPreview(null)} />
          ) : view.showDetails ? (
            <DetailsInspector events={view.liveEvents} workers={view.workers} onClose={() => view.setShowDetails(false)} />
          ) : undefined
        }
        footer={footer}
        history={view.canLoadOlder && (
          <p className="conversation-notice">
            <button type="button" className="quiet-button" disabled={view.loadingOlder} onClick={() => {
              view.prependHeightRef.current = view.scrollRef.current?.scrollHeight ?? null
              view.loadOlder()
            }}>
              {view.loadingOlder ? STRINGS.chat.history.loadingOlder : STRINGS.chat.history.loadOlder}
            </button>
          </p>
        )}
        events={view.events}
        rows={view.rows}
        workers={view.workers}
        onOpenWorker={view.openWorker}
        onPreview={view.openArtifact}
        showJump={view.showJump}
        atLatest={view.atLatest}
        onJump={() => {
          view.returnToLatest()
          view.stickRef.current = true
          if (view.scrollRef.current !== null) view.scrollRef.current.scrollTop = view.scrollRef.current.scrollHeight
          view.setShowJump(false)
        }}
      />
      {view.inspectedWorker !== undefined && (
        <WorkerInspectorSheet
          worker={view.inspectedWorker}
          workers={view.workers}
          rootId={id}
          onOpenWorker={view.setWorkerInspectorId}
          onClose={() => view.setWorkerInspectorId(null)}
        />
      )}
    </>
  )
}
