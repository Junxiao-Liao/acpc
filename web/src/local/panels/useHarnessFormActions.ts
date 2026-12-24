import type { FormEvent } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import type { LocalApi, SessionModel } from '../api'
import { errorMessage, requireSuccess } from '../api'
import { buildHarnessFromForm } from './harnessFormHelpers'
import { STRINGS } from '../../strings'

type HarnessFormActionsOptions = {
  api: LocalApi | undefined
  busy: boolean
  editingId: string | null
  idOverride: string
  commandLine: string
  defaultModel: string
  envText: string
  loginText: string
  consumerSub: boolean
  probedModels: SessionModel[]
  onChanged: () => Promise<void>
  resetForm: () => void
  setStatus: Dispatch<SetStateAction<string>>
  setBusyAction: Dispatch<SetStateAction<string | null>>
}

export function useHarnessFormActions({
  api,
  busy,
  editingId,
  idOverride,
  commandLine,
  defaultModel,
  envText,
  loginText,
  consumerSub,
  probedModels,
  onChanged,
  resetForm,
  setStatus,
  setBusyAction,
}: HarnessFormActionsOptions) {
  const removeHarness = async (targetId: string) => {
    if (api === undefined || busy) return
    setBusyAction(`remove:${targetId}`)
    try {
      requireSuccess(await api.deleteHarness(targetId))
      if (editingId === targetId) resetForm()
      await onChanged()
      setStatus(STRINGS.settings.harnesses.removed(targetId))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.harnesses.removeFailed(targetId)))
    } finally {
      setBusyAction(null)
    }
  }

  const saveForm = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    const built = buildHarnessFromForm({ idOverride, commandLine, defaultModel, envText, loginText, consumerSub })
    if (!built.ok) {
      setStatus(built.error)
      return
    }
    setBusyAction('save-form')
    try {
      let inputToSave = built.input
      if (inputToSave.args.length === 0 && probedModels.length === 0) {
        try {
          const probe = await api.probeHarness(inputToSave)
          if (probe.status === 200 && probe.data?.ok && probe.data.resolved_args) {
            inputToSave = {
              ...inputToSave,
              command: probe.data.resolved_command ?? inputToSave.command,
              args: probe.data.resolved_args,
            }
          }
        } catch {
          void 0
        }
      }
      requireSuccess(await api.saveHarness(built.id, inputToSave))
      if (editingId !== null && editingId !== built.id) requireSuccess(await api.deleteHarness(editingId))
      await onChanged()
      resetForm()
      setStatus(STRINGS.settings.harnesses.savedHarness(built.id))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.errors.local.saveHarness))
    } finally {
      setBusyAction(null)
    }
  }

  return { removeHarness, saveForm }
}
