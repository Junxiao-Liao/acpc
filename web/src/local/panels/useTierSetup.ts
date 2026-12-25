import type { FormEvent } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { STRINGS } from '../../strings'
import type { Harness, TierSetup } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import { toSave } from './tierSetup'

const CONFLICT = 409

function withLead(setup: TierSetup, harnesses: Harness[]): TierSetup {
  if (harnesses.some((harness) => harness.id === setup.lead_harness)) return setup
  return {
    ...setup,
    lead_harness: harnesses[0]?.id ?? null,
    lead_model: null,
    lead_effort: null,
  }
}

export function useTierSetup(harnesses: Harness[], onSaved: () => Promise<void>) {
  const api = window.acpcLocal
  const [draft, setDraft] = useState<TierSetup | null>(null)
  const [revision, setRevision] = useState('')
  const [saving, setSaving] = useState(false)
  const [status, setStatus] = useState('')
  const editCount = useRef(0)

  const load = useCallback(async () => {
    const localApi = window.acpcLocal
    if (localApi === undefined) return null
    return requireData(requireSuccess(await localApi.tierSetup()))
  }, [])

  useEffect(() => {
    let cancelled = false
    load()
      .then((stored) => {
        if (cancelled || stored === null) return
        setDraft(stored.setup)
        setRevision(stored.revision)
      })
      .catch((error) => {
        if (!cancelled) setStatus(errorMessage(error, STRINGS.errors.local.loadTiers))
      })
    return () => {
      cancelled = true
    }
  }, [load])

  const change = (update: (current: TierSetup) => TierSetup) => {
    editCount.current += 1
    setStatus('')
    setDraft((current) => (current === null ? null : update(current)))
  }

  const setup = draft === null ? null : withLead(draft, harnesses)

  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || setup === null || saving) return
    const savedEdit = editCount.current
    setSaving(true)
    try {
      const reply = await api.saveTierSetup(toSave(setup), revision)
      if (reply.status === CONFLICT) {
        setRevision((await load())?.revision ?? revision)
        setStatus(STRINGS.settings.tiers.changedElsewhere)
        return
      }
      const saved = requireData(requireSuccess(reply))
      if (editCount.current === savedEdit) setDraft(saved.setup)
      setRevision(saved.revision)
      await onSaved()
      if (editCount.current === savedEdit) setStatus(STRINGS.settings.tiers.saved)
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.errors.local.saveTierSettings))
    } finally {
      setSaving(false)
    }
  }

  return { setup, change, save, saving, status }
}
