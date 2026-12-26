import { useCallback, useEffect, useRef, useState } from 'react'

import { useActivity } from '../../features/frame/activity'
import type { ShowMessage } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import type { Harness, LocalApi, LocalSettings, Summary } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

function sameMembers(left: ReadonlySet<string>, right: ReadonlySet<string>): boolean {
  return left.size === right.size && [...left].every((id) => right.has(id))
}

function activeAmong(sessions: readonly Summary[], current: ReadonlySet<string>) {
  const next = new Set(
    sessions.filter(({ id, active }) => active ?? current.has(id)).map(({ id }) => id),
  )
  return sameMembers(next, current) ? current : next
}

function tellWorking(
  sessions: readonly Summary[],
  setWorking: (id: string, working: boolean) => void,
) {
  for (const { id, working } of sessions) if (working !== undefined) setWorking(id, working)
}

async function loadLists(api: LocalApi) {
  const [harnesses, settings, sessions] = await Promise.all([
    api.harnesses(),
    api.settings(),
    api.sessions(),
  ])
  return {
    harnesses: requireData(requireSuccess(harnesses)),
    settings: requireData(requireSuccess(settings)),
    sessions: requireData(requireSuccess(sessions)),
  }
}

export function useLocalWorkspaceData(api: LocalApi | undefined, report: ShowMessage) {
  const tell = useProblem(report)
  const [harnesses, setHarnesses] = useState<Harness[] | null>(null)
  const [settings, setSettings] = useState<LocalSettings | null>(null)
  const [sessions, setSessions] = useState<Summary[] | null>(null)
  const [failed, setFailed] = useState(false)
  const [activeIds, setActiveIds] = useState<ReadonlySet<string>>(new Set())
  const latest = useRef(0)
  const loaded = useRef(false)
  const failing = useRef(false)
  const setWorking = useActivity((state) => state.setWorking)

  const refresh = useCallback(async () => {
    if (api === undefined) return
    latest.current += 1
    const request = latest.current
    try {
      const lists = await loadLists(api)
      if (request !== latest.current) return
      setHarnesses(lists.harnesses)
      setSettings(lists.settings)
      setSessions(lists.sessions)
      setActiveIds((current) => activeAmong(lists.sessions, current))
      tellWorking(lists.sessions, setWorking)
      setFailed(false)
      tell(null)
      loaded.current = true
      failing.current = false
    } catch (error) {
      if (request !== latest.current) return
      setFailed(true)
      if (loaded.current && !failing.current)
        tell(errorMessage(error, STRINGS.errors.local.catalogLoadFailed))
      failing.current = true
    }
  }, [api, tell, setWorking])

  useEffect(() => {
    void refresh()
    const visible = () => {
      if (document.visibilityState === 'visible') void refresh()
    }
    document.addEventListener('visibilitychange', visible)
    return () => document.removeEventListener('visibilitychange', visible)
  }, [refresh])

  const markActive = useCallback((id: string, active: boolean) => {
    setActiveIds((current) => {
      const next = new Set(current)
      if (active) next.add(id)
      else next.delete(id)
      return next
    })
  }, [])

  return { harnesses, settings, setSettings, sessions, failed, activeIds, markActive, refresh }
}
