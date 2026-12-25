import { useState } from 'react'
import { STRINGS } from '../../strings'
import type { Harness, HarnessInput } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import type { PanelNotice } from './PanelStatus'
import { emptyToNull } from './tierSetup'

function launchConfig(item: Harness): HarnessInput {
  const { command, args, env, login, consumer_subscription, default_model } = item
  return { command, args, env, login, consumer_subscription, default_model }
}

export function useHarnessModels(harnesses: Harness[], onSaved: () => Promise<void>) {
  const api = window.acpcLocal
  const [edited, setEdited] = useState<Record<string, string>>({})
  const [busyAction, setBusyAction] = useState<string | null>(null)
  const [notice, setNotice] = useState<PanelNotice | null>(null)
  const saved = Object.fromEntries(harnesses.map((item) => [item.id, item.default_model ?? '']))
  const drafts: Record<string, string> = { ...saved, ...edited }

  const setDraft = (id: string, model: string) =>
    setEdited((current) => ({ ...current, [id]: model }))

  const loadModels = async (item: Harness) => {
    if (api === undefined || busyAction !== null) return
    setBusyAction(`load:${item.id}`)
    setNotice(null)
    try {
      const reply = requireData(requireSuccess(await api.probeHarness(launchConfig(item), item.id)))
      if (reply.ok) {
        await onSaved()
        const count = reply.models?.length ?? 0
        setNotice({ text: STRINGS.settings.tiers.modelsLoaded(count, item.id), failed: false })
      } else {
        setNotice({
          text: STRINGS.settings.tiers.modelsNotLoaded(item.id, reply.error),
          failed: true,
        })
      }
    } catch (error) {
      const fallback = STRINGS.settings.tiers.modelsNotLoaded(item.id, undefined)
      setNotice({ text: errorMessage(error, fallback), failed: true })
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
      setNotice({ text: STRINGS.settings.tiers.defaultModelSaved(item.id), failed: false })
    } catch (error) {
      const fallback = STRINGS.settings.tiers.defaultModelNotSaved(item.id)
      setNotice({ text: errorMessage(error, fallback), failed: true })
    } finally {
      setBusyAction(null)
    }
  }

  return { drafts, setDraft, busyAction, notice, loadModels, saveDefaultModel }
}
