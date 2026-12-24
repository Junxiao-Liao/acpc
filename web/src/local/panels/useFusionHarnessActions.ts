import type { Dispatch, SetStateAction } from 'react'
import { STRINGS } from '../../strings'
import type { Harness, LocalApi } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

type FusionHarnessActionsOptions = {
  api: LocalApi | undefined
  busy: boolean
  harnessDraftModels: Record<string, string>
  setBusyAction: Dispatch<SetStateAction<string | null>>
  setStatus: Dispatch<SetStateAction<string>>
  onSaved: () => Promise<void>
}

function emptyToNull(value: string): string | null {
  const trimmed = value.trim()
  return trimmed === '' ? null : trimmed
}

export function useFusionHarnessActions({
  api,
  busy,
  harnessDraftModels,
  setBusyAction,
  setStatus,
  onSaved,
}: FusionHarnessActionsOptions) {
  const probeHarnessModels = async (item: Harness) => {
    if (api === undefined || busy) return
    setBusyAction(`probe:${item.id}`)
    setStatus(STRINGS.settings.fusion.probingModels(item.id))
    try {
      const reply = requireData(
        requireSuccess(
          await api.probeHarness(
            {
              command: item.command,
              args: item.args,
              env: item.env,
              login: item.login,
              consumer_subscription: item.consumer_subscription,
              default_model: item.default_model,
            },
            item.id,
          ),
        ),
      )
      if (reply.ok) {
        await onSaved()
        setStatus(STRINGS.settings.fusion.discoveredModels(reply.models?.length ?? 0, item.id))
      } else {
        setStatus(STRINGS.settings.fusion.probeFailedWithError(item.id, reply.error))
      }
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.fusion.probeFailed(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

  const saveHarnessDefaultModel = async (item: Harness) => {
    if (api === undefined || busy) return
    const nextModel = emptyToNull(harnessDraftModels[item.id] ?? '')
    setBusyAction(`model:${item.id}`)
    try {
      requireSuccess(
        await api.saveHarness(item.id, {
          command: item.command,
          args: item.args,
          env: item.env,
          login: item.login,
          consumer_subscription: item.consumer_subscription,
          default_model: nextModel,
        }),
      )
      await onSaved()
      setStatus(
        STRINGS.settings.fusion.defaultModelSaved(
          item.id,
          nextModel ?? STRINGS.settings.fusion.agentDefault,
        ),
      )
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.fusion.updateModelFailed(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

  return { probeHarnessModels, saveHarnessDefaultModel }
}
