import { ArtifactPane } from '../artifacts/ArtifactPane'
import { CloudEffortControl } from '../controls/CloudEffortControl'
import { CloudTargetControl } from '../controls/CloudTargetControl'
import { ModelSearchControl } from '../controls/ModelSearchControl'
import { PermissionPrompt } from './PermissionPrompt'
import { SecretFormPrompt } from './SecretFormPrompt'
import { SecretTurnControls } from '../controls/SecretTurnControls'
import { UsageBadge } from './UsageBadge'
import type { Conversation as Selection } from '../types'
import { useHostedConversationView } from './useHostedConversationView'
import { Composer } from '../../features/conversation/composer/Composer'
import { ConversationShell } from '../../features/conversation/ConversationShell'
import { DecisionDock } from '../../features/decisions/DecisionDock'
import { getDraft } from '../../features/conversation/useDraft'
import { DetailsInspector } from '../../features/conversation/DetailsInspector'
import { Markdown } from '../../features/conversation/Markdown'
import { CrewStrip } from '../../features/conversation/CrewStrip'
import { WorkerInspectorSheet } from '../../features/conversation/WorkerInspectorSheet'
import { STRINGS } from '../../strings'

export function Conversation({
  selection,
  onClosed,
  attentionCount = 0,
  focusDecisionId = null,
  onDecisionFocusConsumed,
}: {
  selection: Selection
  onClosed: (id: string) => void
  attentionCount?: number
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const hosted = useHostedConversationView(selection, onClosed)
  const view = hosted.view

  const modelControl = hosted.canControlSession && !view.closed ? (
    <div className="inline-control">
      {hosted.supportsMode && hosted.controlModeOptions.length > 0 && (
        <select
          className="quiet-button mode-select"
          aria-label={STRINGS.works.localConversation.executionMode}
          value={hosted.controlModeOptions.some((option) => option.value === hosted.currentMode) ? hosted.currentMode : (hosted.controlModeOptions[0]?.value ?? '')}
          disabled={!view.ready}
          onChange={(event) => {
            const modeId = event.currentTarget.value
            void view.selectMode(modeId).then((selected) => {
              if (selected) hosted.setOptimisticMode(modeId)
            })
          }}
        >
          {hosted.controlModeOptions.map((option) => (
            <option key={option.value} value={option.value}>
              {STRINGS.chat.conversation.modeLabel(option.name)}
            </option>
          ))}
        </select>
      )}
      <ModelSearchControl
        currentModel={hosted.optimisticModel ?? hosted.liveControls.model ?? hosted.effectiveControls?.current_model}
        currentEffort={hosted.optimisticEffort ?? hosted.liveControls.effort ?? (hosted.controlEffortOptions.length === 0 && hosted.liveControls.effortOptions !== undefined ? undefined : hosted.thoughtControl.current)}
        effortOptions={hosted.controlEffortOptions}
        disabled={!view.ready}
        search={view.searchModels}
        onSelect={async (modelId) => {
          const selected = await view.selectModel(modelId)
          if (selected) hosted.setOptimisticModel(modelId)
          return selected
        }}
        onEffortSelect={async (thoughtLevel) => {
          if (await view.selectEffort(thoughtLevel)) hosted.setOptimisticEffort(thoughtLevel)
        }}
        openSignal={hosted.modelControlSignal}
      />
    </div>
  ) : undefined

  const label = selection.kind === 'cloud'
    ? STRINGS.chat.conversation.savedOnHost
    : selection.kind === 'secret'
      ? STRINGS.chat.conversation.secretMemoryOnly
      : selection.origin === 'local'
        ? STRINGS.chat.conversation.localOnThisDevice
        : STRINGS.chat.conversation.liveWork
  const attention = (
    <>
      {selection.kind === 'work' && (
        <span className="work-chip">
          {selection.origin === 'local' ? STRINGS.chat.conversation.remoteLocalWork : STRINGS.chat.conversation.hostedWork}
          {selection.harness ? STRINGS.common.separators.middleDotSuffix(selection.harness) : ''}
        </span>
      )}
      {attentionCount > 0 && <span className="nav-badge">{STRINGS.chat.conversation.needsAttention(attentionCount)}</span>}
      <UsageBadge events={view.liveEvents} logicalId={selection.id} />
    </>
  )
  const actions = (
    <>
      {hosted.canSwitch && !view.closed && (
        <button type="button" className="quiet-button" onClick={() => hosted.setShowSwitch((value) => !value)}>
          {STRINGS.works.localConversation.switchHarness}
        </button>
      )}
      {!view.closed && (
        <button type="button" className="quiet-button" onClick={() => hosted.setShowDetails((value) => !value)}>
          {STRINGS.works.localConversation.details}
        </button>
      )}
      {selection.kind === 'cloud' && !view.closed && (
        <>
          <CloudTargetControl
            chatId={selection.id}
            idle={!view.sending && !hosted.activeTurn && (view.preview === null || ['idle', 'saved', 'failed', 'unknown'].includes(view.preview.status))}
            onSwitch={view.switchCloudTarget}
          />
          <CloudEffortControl chatId={selection.id} refreshKey={view.sending} />
        </>
      )}
      {selection.kind === 'secret' && (
        <>
          <span className="memory-chip">
            {hosted.expiresAt !== null ? STRINGS.chat.conversation.memoryOnlyExpiry(new Date(hosted.expiresAt).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })) : STRINGS.chat.conversation.memoryOnly}
          </span>
          <button type="button" className="quiet-button" onClick={() => void view.closeChat()} disabled={view.closing}>
            {STRINGS.chat.conversation.closeSecretChat}
          </button>
          <span className="menu-note">{STRINGS.chat.conversation.closeSecretNotice}</span>
        </>
      )}
      {selection.kind === 'work' && (
        <>
          <button type="button" className="quiet-button" onClick={() => void view.closeChat()} disabled={view.closing}>
            {STRINGS.chat.conversation.detachWork}
          </button>
          <span className="menu-note">
            {selection.origin === 'local' ? STRINGS.chat.conversation.detachNotice : STRINGS.chat.conversation.closeHostedWorkNotice}
          </span>
        </>
      )}
    </>
  )
  const footer = (
    <>
      {hosted.showSwitch && hosted.canSwitch && !view.closed && (
        <section className="create-panel" aria-label={STRINGS.works.localConversation.switchHarness}>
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
            origin: selection.kind === 'secret' ? STRINGS.chat.conversation.secretChat : STRINGS.chat.conversation.work,
            scope: selection.title,
            details: STRINGS.chat.forms.typedFormInput,
            body: <SecretFormPrompt chatId={selection.id} pending={form} kind={selection.kind === 'work' ? 'work' : 'secret'} key={form.id} />,
          })),
          ...hosted.approvals.map((card) => ({
            id: card.id,
            title: card.title,
            origin: card.origin ?? (selection.kind === 'work' ? (selection.origin === 'local' ? STRINGS.chat.conversation.localWork : STRINGS.chat.conversation.hostedWork) : STRINGS.chat.conversation.secretChat),
            scope: selection.title,
            details: STRINGS.chat.permission.permissionRequest,
            body: <PermissionPrompt key={card.id} card={card} decide={view.decidePermission} />,
          })),
        ]}
        focusDecisionId={focusDecisionId}
        onFocusConsumed={onDecisionFocusConsumed}
      />
      {hosted.interactive && (
        <SecretTurnControls turns={hosted.turns} stop={view.stopTurn} />
      )}
      {view.earlierHistoryUnavailable && <p className="conversation-notice">{STRINGS.chat.conversation.earlierHistoryUnavailable}</p>}
      {view.notice !== null && <p role="status" className="conversation-notice">{view.notice}</p>}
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

  return (
    <>
      <ConversationShell
        title={selection.title}
        label={label}
        attention={attention}
        actions={actions}
        scrollRef={hosted.scrollRef}
        onScroll={hosted.onScroll}
        inspector={
          !view.closed && hosted.preview !== null ? (
            <ArtifactPane artifact={hosted.preview} onClose={() => hosted.setPreview(null)} />
          ) : hosted.showDetails && !view.closed ? (
            <DetailsInspector events={view.liveEvents} workers={hosted.workers} onClose={() => hosted.setShowDetails(false)} />
          ) : undefined
        }
        footer={footer}
        history={view.canLoadOlder && (
          <div className="history-more">
            <button
              type="button"
              className="quiet-button"
              disabled={view.loadingOlder}
              onClick={() => {
                hosted.prependHeightRef.current = hosted.scrollRef.current?.scrollHeight ?? null
                view.loadOlder()
              }}
            >
              {STRINGS.chat.history.loadOlder}
            </button>
          </div>
        )}
        events={view.events}
        rows={view.rows}
        workers={hosted.workers}
        onOpenWorker={hosted.openWorker}
        onPreview={hosted.openArtifact}
        afterTranscript={view.preview !== null && view.preview.status !== 'idle' && view.preview.status !== 'saved' && (
          <section className="provisional-preview" aria-label={STRINGS.chat.conversation.unsavedReplyPreview}>
            <div className="row-meta">
              {STRINGS.chat.conversation.unsavedPrefix} {STRINGS.chat.conversation.attemptStatus(view.preview.status)}
            </div>
            {typeof view.preview.text === 'string' && view.preview.text !== '' && <Markdown source={view.preview.text} />}
          </section>
        )}
        showJump={hosted.showJump}
        atLatest={view.atLatest}
        onJump={() => {
          view.returnToLatest()
          hosted.stickRef.current = true
          if (hosted.scrollRef.current !== null) hosted.scrollRef.current.scrollTop = hosted.scrollRef.current.scrollHeight
          hosted.setShowJump(false)
        }}
      />
      {hosted.inspectedWorker !== undefined && (
        <WorkerInspectorSheet
          worker={hosted.inspectedWorker}
          workers={hosted.workers}
          rootId={selection.id}
          onOpenWorker={hosted.setWorkerInspectorId}
          onClose={() => hosted.setWorkerInspectorId(null)}
        />
      )}
    </>
  )
}
