import { useCallback, useEffect, useRef, useState } from 'react'

import { useActivity } from '../../features/frame/activity'
import { STRINGS } from '../../strings'
import type { Harness, LocalApi, LocalSettings, Summary } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

function sameMembers(left: ReadonlySet<string>, right: ReadonlySet<string>): boolean {
  return left.size === right.size && [...left].every((id) => right.has(id))
}

export function useLocalWorkspaceData(
  api: LocalApi | undefined,
  report: (message: string) => void,
) {
  const [harnesses, setHarnesses] = useState<Harness[] | null>(null)
  const [settings, setSettings] = useState<LocalSettings | null>(null)
  const [sessions, setSessions] = useState<Summary[] | null>(null)
  const [failed, setFailed] = useState(false)
  const [activeIds, setActiveIds] = useState<ReadonlySet<string>>(new Set())
  const latest = useRef(0)
  const setWorking = useActivity((state) => state.setWorking)

  const refresh = useCallback(async () => {
    if (api === undefined) return
    latest.current += 1
    const request = latest.current
    try {
      const [harnessReply, settingsReply, sessionReply] = await Promise.all([
        api.harnesses(),
        api.settings(),
        api.sessions(),
      ])
      const harnessList = requireData(requireSuccess(harnessReply))
      const loadedSettings = requireData(requireSuccess(settingsReply))
      const sessionList = requireData(requireSuccess(sessionReply))
      if (request !== latest.current) return
      setHarnesses(harnessList)
      setSettings(loadedSettings)
      setSessions(sessionList)
      setActiveIds((current) => {
        const next = new Set(
          sessionList
            .filter(({ id, active }) => active ?? current.has(id))
            .map((session) => session.id),
        )
        return sameMembers(next, current) ? current : next
      })
      for (const { id, working } of sessionList) if (working !== undefined) setWorking(id, working)
      setFailed(false)
    } catch (error) {
      if (request !== latest.current) return
      setFailed(true)
      report(errorMessage(error, STRINGS.errors.local.catalogLoadFailed))
    }
  }, [api, report, setWorking])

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
