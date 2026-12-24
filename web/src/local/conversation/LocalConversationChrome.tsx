import { ModelSearchControl } from '../../hosted/controls/ModelSearchControl'
import { UsageBadge } from '../../hosted/conversation/UsageBadge'
import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import type { useLocalConversationView } from './useLocalConversationView'

type LocalConversation = ReturnType<typeof useLocalConversationView>

export function LocalConversationModelControl({
  view,
  active,
  busy,
}: {
  view: LocalConversation
  active: boolean
  busy: boolean
}) {
  if (!active) return undefined
  return (
    <div className="inline-control">
      <select
        className="quiet-button mode-select"
        aria-label={STRINGS.works.localConversation.executionMode}
        value={
          view.controlModeOptions.some((option) => option.value === view.currentMode)
            ? view.currentMode
            : (view.controlModeOptions[0]?.value ?? '')
        }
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
        currentEffort={
          view.liveControls.effort ??
          (view.controlEffortOptions.length === 0 && view.liveControls.effortOptions !== undefined
            ? undefined
            : view.thoughtControl.current)
        }
        effortOptions={view.controlEffortOptions}
        disabled={view.actions.actionBusy || busy || view.controlsState.busy}
        search={view.controlsState.searchModels}
        onSelect={view.controlsState.selectModel}
        onEffortSelect={view.controlsState.selectEffort}
        openSignal={view.modelControlSignal}
      />
    </div>
  )
}

export function LocalConversationAttention({ view, id }: { view: LocalConversation; id: string }) {
  return (
    <>
      {view.bridged && (
        <span className="work-chip">{STRINGS.works.localConversation.bridgeLive}</span>
      )}
      <UsageBadge events={view.liveEvents} logicalId={id} />
    </>
  )
}

type LocalConversationActionsProps = {
  view: LocalConversation
  active: boolean
  busy: boolean
  harnesses: Harness[]
  onResume: () => Promise<boolean>
  onRelease: () => void
}

export function LocalConversationActions({
  view,
  active,
  busy,
  harnesses,
  onResume,
  onRelease,
}: LocalConversationActionsProps) {
  return (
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
      <button
        type="button"
        className="quiet-button"
        onClick={() => view.setShowDetails((value) => !value)}
      >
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
}
