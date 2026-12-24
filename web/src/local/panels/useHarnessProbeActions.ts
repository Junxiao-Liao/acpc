import type { Dispatch, SetStateAction } from 'react'
import { STRINGS } from '../../strings'
import type { Harness, LocalApi, SessionModel } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import { buildHarnessFromForm, formatCommandLine } from './harnessFormHelpers'

type HarnessProbeActionsOptions = {
  api: LocalApi | undefined
  busy: boolean
  editingId: string | null
  idOverride: string
  commandLine: string
  defaultModel: string
  envText: string
  loginText: string
  consumerSub: boolean
  onChanged: () => Promise<void>
  setCommandLine: Dispatch<SetStateAction<string>>
  setDefaultModel: Dispatch<SetStateAction<string>>
  setProbedModels: Dispatch<SetStateAction<SessionModel[]>>
  setProbeStatus: Dispatch<SetStateAction<string>>
  setStatus: Dispatch<SetStateAction<string>>
  setBusyAction: Dispatch<SetStateAction<string | null>>
}

type ProbeSuccessReply = {
  resolved_command?: string | null
  resolved_args?: string[] | null
  models?: SessionModel[] | null
  current_model?: string | null
  summary: string
}

async function applySuccessfulFormProbe(
  reply: ProbeSuccessReply,
  targetId: string | undefined,
  defaultModel: string,
  onChanged: () => Promise<void>,
  setCommandLine: Dispatch<SetStateAction<string>>,
  setDefaultModel: Dispatch<SetStateAction<string>>,
  setProbedModels: Dispatch<SetStateAction<SessionModel[]>>,
  setProbeStatus: Dispatch<SetStateAction<string>>,
) {
  if (reply.resolved_command && reply.resolved_args) {
    setCommandLine(formatCommandLine(reply.resolved_command, reply.resolved_args))
  }
  if (reply.models && reply.models.length > 0) {
    setProbedModels(reply.models)
    if (defaultModel.trim() === '' && reply.current_model) setDefaultModel(reply.current_model)
  }
  if (targetId) await onChanged()
  setProbeStatus(STRINGS.settings.harnesses.probeOk(reply.summary))
}

export function useHarnessProbeActions({
  api,
  busy,
  editingId,
  idOverride,
  commandLine,
  defaultModel,
  envText,
  loginText,
  consumerSub,
  onChanged,
  setCommandLine,
  setDefaultModel,
  setProbedModels,
  setProbeStatus,
  setStatus,
  setBusyAction,
}: HarnessProbeActionsOptions) {
  const probeConfigured = async (item: Harness) => {
    if (api === undefined || busy) return
    setBusyAction(`probe:${item.id}`)
    setStatus(STRINGS.settings.harnesses.probingHarness(item.id))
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
        await onChanged()
        const modelCount = reply.models?.length ?? 0
        setStatus(
          STRINGS.settings.harnesses.probeConfiguredSuccess(item.id, reply.summary, modelCount),
        )
      } else {
        setStatus(STRINGS.settings.harnesses.probeFailedWithError(item.id, reply.error))
      }
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.harnesses.probeFailed(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

  const probeForm = async () => {
    if (api === undefined || busy) return
    const built = buildHarnessFromForm({
      idOverride,
      commandLine,
      defaultModel,
      envText,
      loginText,
      consumerSub,
    })
    if (!built.ok) {
      setProbeStatus(built.error)
      return
    }
    setBusyAction('probe-form')
    setProbeStatus(STRINGS.settings.harnesses.testingHandshake)
    try {
      const targetId = editingId ?? undefined
      const reply = requireData(requireSuccess(await api.probeHarness(built.input, targetId)))
      if (reply.ok) {
        await applySuccessfulFormProbe(
          reply,
          targetId,
          defaultModel,
          onChanged,
          setCommandLine,
          setDefaultModel,
          setProbedModels,
          setProbeStatus,
        )
      } else {
        setProbeStatus(STRINGS.settings.harnesses.probeStatusFailed(reply.error))
      }
    } catch (error) {
      setProbeStatus(errorMessage(error, STRINGS.settings.harnesses.handshakeFailed))
    } finally {
      setBusyAction(null)
    }
  }

  return { probeConfigured, probeForm }
}
