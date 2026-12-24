import { STRINGS } from '../../strings'
import { ModelSearchControl } from '../controls/ModelSearchControl'
import type { useHostedConversationView } from './useHostedConversationView'

type HostedConversation = ReturnType<typeof useHostedConversationView>

type ConversationModelControlProps = {
  hosted: HostedConversation
  view: HostedConversation['view']
}

export function ConversationModelControl({ hosted, view }: ConversationModelControlProps) {
  if (!hosted.canControlSession || view.closed) return undefined
  return (
    <div className="inline-control">
      {hosted.supportsMode && hosted.controlModeOptions.length > 0 && (
        <select
          className="quiet-button mode-select"
          aria-label={STRINGS.works.localConversation.executionMode}
          value={
            hosted.controlModeOptions.some((option) => option.value === hosted.currentMode)
              ? hosted.currentMode
              : (hosted.controlModeOptions[0]?.value ?? '')
          }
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
        currentModel={
          hosted.optimisticModel ??
          hosted.liveControls.model ??
          hosted.effectiveControls?.current_model
        }
        currentEffort={
          hosted.optimisticEffort ??
          hosted.liveControls.effort ??
          (hosted.controlEffortOptions.length === 0 &&
          hosted.liveControls.effortOptions !== undefined
            ? undefined
            : hosted.thoughtControl.current)
        }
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
  )
}
