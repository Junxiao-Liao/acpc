import { useCallback, useEffect, useState } from 'react'
import { rememberTheme } from '../../features/appearance/theme'
import { STRINGS } from '../../strings'
import type { Harness, LocalApi, LocalSettings, Summary } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

export type ActivePanel = 'none' | 'harnesses' | 'tiers' | 'models'

export function useLocalWorkspaceData(api: LocalApi | undefined) {
  const [harnesses, setHarnesses] = useState<Harness[] | null>(null)
  const [settings, setSettings] = useState<LocalSettings | null>(null)
  const [savingTheme, setSavingTheme] = useState(false)
  const [sessions, setSessions] = useState<Summary[] | null>(null)
  const [harness, setHarness] = useState('')
  const [panel, setPanel] = useState<ActivePanel>('none')
  const [notice, setNotice] = useState('')
  const [activeIds, setActiveIds] = useState<ReadonlySet<string>>(new Set())

  const refresh = useCallback(async () => {
    if (api === undefined) return
    try {
      const [harnessReply, settingsReply, sessionReply] = await Promise.all([
        api.harnesses(),
        api.settings(),
        api.sessions(),
      ])
      const harnessList = requireData(requireSuccess(harnessReply))
      const loadedSettings = requireData(requireSuccess(settingsReply))
      const sessionList = requireData(requireSuccess(sessionReply))
      setHarnesses(harnessList)
      setSettings(loadedSettings)
      setSessions(sessionList)
      setActiveIds((current) => {
        const next = new Set<string>()
        for (const session of sessionList) {
          if (session.active === true || (session.active === undefined && current.has(session.id)))
            next.add(session.id)
        }
        if (next.size === current.size && [...next].every((id) => current.has(id))) return current
        return next
      })
      const preferred =
        loadedSettings.lead_harness &&
        harnessList.some((item) => item.id === loadedSettings.lead_harness)
          ? loadedSettings.lead_harness
          : (harnessList[0]?.id ?? '')
      setHarness((current) =>
        harnessList.some((item) => item.id === current) ? current : preferred,
      )
      if (harnessList.length === 0) setPanel('harnesses')
      setNotice('')
    } catch (error) {
      setNotice(errorMessage(error, STRINGS.errors.local.catalogLoadFailed))
    }
  }, [api])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const chooseTheme = useCallback(
    (choice: 'auto' | 'light' | 'dark') => {
      rememberTheme(choice)
      if (api === undefined || settings === null || savingTheme) return
      const next = { ...settings, theme: choice }
      setSettings(next)
      setSavingTheme(true)
      void api
        .saveSettings(next)
        .then((reply) => {
          if (reply.status < 200 || reply.status >= 300)
            setNotice(reply.error ?? STRINGS.errors.local.saveThemePreference)
        })
        .catch(() => setNotice(STRINGS.errors.local.saveThemePreference))
        .finally(() => setSavingTheme(false))
    },
    [api, settings, savingTheme],
  )

  return {
    harnesses,
    settings,
    savingTheme,
    sessions,
    harness,
    setHarness,
    panel,
    setPanel,
    notice,
    setNotice,
    activeIds,
    setActiveIds,
    refresh,
    chooseTheme,
  }
}
