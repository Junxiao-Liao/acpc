import { ApprovalModeMenu } from '../../features/models/ApprovalModeMenu'
import { ModelMenu } from '../../features/models/ModelMenu'
import { agentOfNextTurn } from '../../hosted/controls/nextTurn'
import type { LocalConversationState } from './useLocalConversationView'

export function LocalControlMenus({
  view,
  busy,
  harness,
}: {
  view: LocalConversationState
  busy: boolean
  harness?: string
}) {
  const { controlsState, liveControls, controlEffortOptions } = view
  const disabled = view.actions.actionBusy || busy || controlsState.busy
  const model = liveControls.model ?? controlsState.controls?.current_model
  const models = controlsState.controls?.models
  const current = { harness, model, givenName: models?.find(({ id }) => id === model)?.name }
  const withdrawnEffort =
    controlEffortOptions.length === 0 && liveControls.effortOptions !== undefined
  return (
    <>
      <ApprovalModeMenu
        modes={view.controlModeOptions}
        current={view.currentMode}
        disabled={disabled}
        onChange={(mode) => void controlsState.selectMode(mode)}
      />
      <ModelMenu
        source={{ kind: 'search', harness: harness ?? '', search: controlsState.searchModels }}
        current={current}
        next={agentOfNextTurn(current, liveControls.nextTurn, models)}
        effort={{
          current:
            liveControls.effort ?? (withdrawnEffort ? undefined : view.thoughtControl.current),
          options: controlEffortOptions,
          onChange: (value) => controlsState.selectEffort(value),
        }}
        disabled={disabled}
        openSignal={view.modelControlSignal}
        onChoose={({ id }) => controlsState.selectModel(id)}
      />
    </>
  )
}
