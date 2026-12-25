import { useState } from 'react'
import { STRINGS } from '../../strings'
import type { Harness, HarnessInput } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import { emptyToNull } from './tierSetup'

function launchConfig(item: Harness): HarnessInput {
  const { command, args, env, login, consumer_subscription, default_model } = item
  return { command, args, env, login, consumer_subscription, default_model }
}

export function useHarnessModels(harnesses: Harness[], onSaved: () => Promise<void>) {
  const api = window.acpcLocal
  const [edited, setEdited] = useState<Record<string, string>>({})
  const [busyAction, setBusyAction] = useState<string | null>(null)
  const [status, setStatus] = useState('')
  const saved = Object.fromEntries(harnesses.map((item) => [item.id, item.default_model ?? '']))
  const drafts: Record<string, string> = { ...saved, ...edited }

  const setDraft = (id: string, model: string) =>
    setEdited((current) => ({ ...current, [id]: model }))

  const loadModels = async (item: Harness) => {
    if (api === undefined || busyAction !== null) return
    setBusyAction(`load:${item.id}`)
    setStatus('')
    try {
      const reply = requireData(requireSuccess(await api.probeHarness(launchConfig(item), item.id)))
      if (reply.ok) {
        await onSaved()
        setStatus(STRINGS.settings.tiers.modelsLoaded(reply.models?.length ?? 0, item.id))
      } else {
        setStatus(STRINGS.settings.tiers.modelsNotLoaded(item.id, reply.error))
      }
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.tiers.modelsNotLoaded(item.id, undefined)))
    } finally {
      setBusyAction(null)
    }
  }

  const saveDefaultModel = async (item: Harness) => {
    if (api === undefined || busyAction !== null) return
    const model = emptyToNull(drafts[item.id] ?? '')
    setBusyAction(`save:${item.id}`)
    try {
      requireSuccess(
        await api.saveHarness(item.id, { ...launchConfig(item), default_model: model }),
      )
      await onSaved()
      setEdited(({ [item.id]: typed, ...others }) =>
        typed === undefined || emptyToNull(typed) === model
          ? others
          : { ...others, [item.id]: typed },
      )
      setStatus(STRINGS.settings.tiers.defaultModelSaved(item.id))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.tiers.defaultModelNotSaved(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

  return { drafts, setDraft, busyAction, status, loadModels, saveDefaultModel }
}
