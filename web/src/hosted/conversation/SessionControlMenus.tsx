import { ApprovalModeMenu } from '../../features/models/ApprovalModeMenu'
import { ModelMenu } from '../../features/models/ModelMenu'
import type { useHostedConversationView } from './useHostedConversationView'

type HostedConversation = ReturnType<typeof useHostedConversationView>

function currentEffort(hosted: HostedConversation): string | undefined {
  if (hosted.optimisticEffort !== undefined) return hosted.optimisticEffort
  if (hosted.liveControls.effort !== undefined) return hosted.liveControls.effort
  const withdrawn =
    hosted.controlEffortOptions.length === 0 && hosted.liveControls.effortOptions !== undefined
  return withdrawn ? undefined : hosted.thoughtControl.current
}

export function SessionControlMenus({
  hosted,
  harness,
}: {
  hosted: HostedConversation
  harness?: string
}) {
  const { view } = hosted
  if (!hosted.canControlSession || view.closed) return null
  const model =
    hosted.optimisticModel ??
    hosted.liveControls.model ??
    hosted.effectiveControls?.current_model ??
    null
  const name = hosted.effectiveControls?.models.find(({ id }) => id === model)?.name
  return (
    <>
      {hosted.supportsMode && hosted.controlModeOptions.length > 0 && (
        <ApprovalModeMenu
          modes={hosted.controlModeOptions}
          current={hosted.currentMode}
          disabled={!view.ready}
          onChange={(modeId) => {
            void view.selectMode(modeId).then((selected) => {
              if (selected) hosted.setOptimisticMode(modeId)
            })
          }}
        />
      )}
      <ModelMenu
        source={{ kind: 'search', harness: harness ?? '', search: view.searchModels }}
        current={{ harness, model, name }}
        effort={{
          current: currentEffort(hosted),
          options: hosted.controlEffortOptions,
          onChange: async (thoughtLevel) => {
            if (await view.selectEffort(thoughtLevel)) hosted.setOptimisticEffort(thoughtLevel)
          },
        }}
        disabled={!view.ready}
        openSignal={hosted.modelControlSignal}
        onChoose={async ({ id }) => {
          const selected = await view.selectModel(id)
          if (selected) hosted.setOptimisticModel(id)
          return selected
        }}
      />
    </>
  )
}
