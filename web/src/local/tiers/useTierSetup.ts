import { useCallback, useEffect, useRef, useState } from 'react'

import type { SaveState } from '../../features/settings/SaveMark'
import { STRINGS } from '../../strings'
import type { Harness, LocalApi, TierSetup, TierSetupReply } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import { toSave } from './tierSetup'

const CONFLICT = 409

type TierProblem =
  { kind: 'conflict'; other: TierSetupReply } | { kind: 'loading' | 'saving'; text: string }

function withLead(setup: TierSetup, harnesses: Harness[]): TierSetup {
  if (harnesses.some((harness) => harness.id === setup.lead_harness)) return setup
  return {
    ...setup,
    lead_harness: harnesses[0]?.id ?? null,
    lead_model: null,
    lead_effort: null,
  }
}

const stored = async (api: LocalApi) => requireData(requireSuccess(await api.tierSetup()))

const sameSetup = (left: TierSetup, right: TierSetup) =>
  JSON.stringify(toSave(left)) === JSON.stringify(toSave(right))

export function useTierSetup(
  api: LocalApi | undefined,
  harnesses: Harness[],
  onSaved: () => Promise<void>,
) {
  const [setup, setSetup] = useState<TierSetup | null>(null)
  const [saveState, setSaveState] = useState<SaveState>('untouched')
  const [problem, setProblem] = useState<TierProblem | null>(null)
  const wanted = useRef<TierSetup | null>(null)
  const saved = useRef<TierSetupReply | null>(null)
  const saving = useRef(false)

  const show = useCallback((reply: TierSetupReply) => {
    saved.current = reply
    wanted.current = reply.setup
    setSetup(reply.setup)
    setProblem(null)
  }, [])

  const load = useCallback(async () => {
    if (api === undefined) return
    try {
      show(await stored(api))
    } catch (error) {
      setProblem({
        kind: 'loading',
        text: errorMessage(error, STRINGS.errors.local.loadTiers),
      })
    }
  }, [api, show])
  useEffect(() => {
    void load()
  }, [load])

  const saveOnce = async (local: LocalApi, next: TierSetup, revision: string) => {
    const reply = await local.saveTierSetup(toSave(next), revision)
    if (reply.status === CONFLICT) {
      setProblem({ kind: 'conflict', other: await stored(local) })
      return false
    }
    saved.current = { setup: next, revision: requireData(requireSuccess(reply)).revision }
    return true
  }

  const save = async () => {
    if (api === undefined || saving.current) return
    saving.current = true
    setSaveState('saving')
    setProblem(null)
    let accepted = true
    try {
      while (
        accepted &&
        wanted.current !== null &&
        saved.current !== null &&
        !sameSetup(wanted.current, saved.current.setup)
      )
        accepted = await saveOnce(api, wanted.current, saved.current.revision)
      setSaveState(accepted ? 'saved' : 'untouched')
      if (accepted) await onSaved()
    } catch (error) {
      setSaveState('untouched')
      setProblem({
        kind: 'saving',
        text: errorMessage(error, STRINGS.errors.local.saveTierSettings),
      })
    } finally {
      saving.current = false
    }
  }

  const change = (update: (current: TierSetup) => TierSetup) => {
    if (wanted.current === null) return
    const next = update(withLead(wanted.current, harnesses))
    wanted.current = next
    setSetup(next)
    if (problem?.kind !== 'conflict') void save()
  }

  const keepMine = () => {
    if (problem?.kind !== 'conflict') return
    saved.current = problem.other
    void save()
  }
  const takeOther = () => {
    if (problem?.kind === 'conflict') show(problem.other)
  }

  return {
    setup: setup === null ? null : withLead(setup, harnesses),
    change,
    saveState,
    problem,
    keepMine,
    takeOther,
    retry: () => void (setup === null ? load() : save()),
  }
}
