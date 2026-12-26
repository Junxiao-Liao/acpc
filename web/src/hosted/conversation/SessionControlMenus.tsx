import { ApprovalModeMenu } from '../../features/models/ApprovalModeMenu'
import { ModelMenu } from '../../features/models/ModelMenu'
import { agentOfNextTurn } from '../controls/nextTurn'
import type { HostedConversation } from './useHostedConversationView'

function currentEffort(hosted: HostedConversation): string | undefined {
  if (hosted.optimisticEffort !== undefined) return hosted.optimisticEffort
  if (hosted.liveControls.effort !== undefined) return hosted.liveControls.effort
  const withdrawn =
    hosted.controlEffortOptions.length === 0 && hosted.liveControls.effortOptions !== undefined
  return withdrawn ? undefined : hosted.thoughtControl.current
}

export function SessionControlMenus({
  hosted,
  offline,
  harness,
}: {
  hosted: HostedConversation
  offline: boolean
  harness?: string | null
}) {
  const { view } = hosted
  if (!hosted.canControlSession || view.closed) return null
  const { id: model, name: givenName } = hosted.currentModel ?? {}
  const current = { harness, model, givenName }
  const { nextTurn } = hosted.liveControls
  return (
    <>
      {hosted.supportsMode && hosted.controlModeOptions.length > 0 && (
        <ApprovalModeMenu
          modes={hosted.controlModeOptions}
          current={hosted.currentMode}
          disabled={!view.ready || offline}
          onChange={(modeId) => {
            void view.selectMode(modeId).then((selected) => {
              if (selected) hosted.setOptimisticMode(modeId)
            })
          }}
        />
      )}
      <ModelMenu
        source={{ kind: 'search', harness: harness ?? '', search: view.searchModels }}
        current={current}
        next={agentOfNextTurn(current, nextTurn, hosted.effectiveControls?.models)}
        effort={{
          current: currentEffort(hosted),
          options: hosted.controlEffortOptions,
          onChange: async (thoughtLevel) => {
            if (await view.selectEffort(thoughtLevel)) hosted.setOptimisticEffort(thoughtLevel)
          },
        }}
        disabled={!view.ready || offline}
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
