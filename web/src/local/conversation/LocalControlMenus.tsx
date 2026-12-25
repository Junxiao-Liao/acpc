import { ApprovalModeMenu } from '../../features/models/ApprovalModeMenu'
import { ModelMenu } from '../../features/models/ModelMenu'
import type { useLocalConversationView } from './useLocalConversationView'

type LocalConversation = ReturnType<typeof useLocalConversationView>

export function LocalControlMenus({
  view,
  busy,
  harness,
}: {
  view: LocalConversation
  busy: boolean
  harness?: string
}) {
  const { controlsState, liveControls, controlEffortOptions } = view
  const disabled = view.actions.actionBusy || busy || controlsState.busy
  const model = liveControls.model ?? controlsState.controls?.current_model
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
        current={{
          harness,
          model,
          name: controlsState.controls?.models.find(({ id }) => id === model)?.name,
        }}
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
