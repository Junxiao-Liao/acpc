import { useCallback, useEffect, useRef, useState } from 'react'

import type {
  Harness,
  LocalSettings,
  LoginStatus,
  Summary,
} from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import { rememberTheme } from '../../features/appearance/theme'
import { useLocalAttention } from './useLocalAttention'
import { STRINGS } from '../../strings'

export type ActivePanel = 'none' | 'harnesses' | 'tiers' | 'models'

export function useLocalWorkspace() {
  const api = window.acpcLocal
  const [harnesses, setHarnesses] = useState<Harness[] | null>(null)
  const [settings, setSettings] = useState<LocalSettings | null>(null)
  const [savingTheme, setSavingTheme] = useState(false)
  const [sessions, setSessions] = useState<Summary[] | null>(null)
  const [harness, setHarness] = useState('')
  const [panel, setPanel] = useState<ActivePanel>('none')
  const [navCollapsed, setNavCollapsed] = useState(true)
  const [notice, setNotice] = useState('')
  const [loginStatus, setLoginStatus] = useState<LoginStatus | null>(null)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [sessionQuery, setSessionQuery] = useState('')
  const [activeIds, setActiveIds] = useState<ReadonlySet<string>>(new Set())
  const [busyLabel, setBusyLabel] = useState<string | null>(null)
  const loginPollRef = useRef<{ cancelled: boolean; timer?: ReturnType<typeof setTimeout> }>({ cancelled: false })
  const busy = busyLabel !== null

  const stopLoginPoll = useCallback(() => {
    loginPollRef.current.cancelled = true
    if (loginPollRef.current.timer !== undefined) {
      clearTimeout(loginPollRef.current.timer)
      loginPollRef.current.timer = undefined
    }
  }, [])

  useEffect(() => {
    return () => stopLoginPoll()
  }, [stopLoginPoll])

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
          if (session.active === true || (session.active === undefined && current.has(session.id))) next.add(session.id)
        }
        if (next.size === current.size && [...next].every((id) => current.has(id))) return current
        return next
      })
      const preferred = loadedSettings.lead_harness && harnessList.some((item) => item.id === loadedSettings.lead_harness)
        ? loadedSettings.lead_harness
        : harnessList[0]?.id ?? ''
      setHarness((current) => harnessList.some((item) => item.id === current) ? current : preferred)
      if (harnessList.length === 0) setPanel('harnesses')
      setNotice('')
    } catch (error) {
      setNotice(errorMessage(error, STRINGS.errors.local.catalogLoadFailed))
    }
  }, [api])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const selectSession = useCallback((id: string) => setSelectedId(id), [])
  const closeNavigation = useCallback(() => setNavCollapsed(true), [])
  const attention = useLocalAttention({
    api,
    sessions,
    activeIds,
    selectedId,
    selectSession,
    closeNavigation,
    setNotice,
  })

  const chooseTheme = useCallback((choice: 'auto' | 'light' | 'dark') => {
    rememberTheme(choice)
    if (api === undefined || settings === null || savingTheme) return
    const next = { ...settings, theme: choice }
    setSettings(next)
    setSavingTheme(true)
    void api.saveSettings(next).then((reply) => {
      if (reply.status < 200 || reply.status >= 300) setNotice(reply.error ?? STRINGS.errors.local.saveThemePreference)
    }).catch(() => setNotice(STRINGS.errors.local.saveThemePreference)).finally(() => setSavingTheme(false))
  }, [api, settings, savingTheme])

  const mutate = async (label: string, action: () => Promise<void>) => {
    if (busy) return
    setBusyLabel(label)
    try {
      await action()
    } finally {
      setBusyLabel(null)
    }
  }

  const create = () =>
    mutate(STRINGS.works.localWorkspace.startingSession(harness), async () => {
      if (api === undefined || harness === '') return
      try {
        const created = requireData(requireSuccess(await api.create(harness)))
        setActiveIds((current) => new Set(current).add(created.id))
        setSelectedId(created.id)
        setNavCollapsed(true)
        setPanel('none')
        await refresh()
      } catch (error) {
        setNotice(errorMessage(error, STRINGS.errors.local.startSession))
      }
    })

  const startLogin = () =>
    mutate(STRINGS.works.localWorkspace.startingLogin(harness), async () => {
      if (api === undefined || harness === '') return
      stopLoginPoll()
      const targetHarness = harness
      try {
        const reply = await api.startLogin(targetHarness)
        if (reply.status === 404) {
          setNotice(STRINGS.works.localWorkspace.noLoginConfigured(targetHarness))
          return
        }
        const started = requireData(requireSuccess(reply))
        setLoginStatus(started.status)
        const state = { cancelled: false as boolean, timer: undefined as ReturnType<typeof setTimeout> | undefined }
        loginPollRef.current = state
        let attempts = 0
        const step = async () => {
          if (state.cancelled || attempts >= 90) return
          attempts += 1
          try {
            const next = await api.pollLogin(targetHarness, started.attempt_id)
            if (state.cancelled) return
            if (next.status !== 200 || next.data === null) return
            setLoginStatus(next.data.status)
            if (next.data.status.state === 'succeeded' || next.data.status.state === 'failed') return
          } catch {
            if (state.cancelled) return
          }
          state.timer = setTimeout(() => void step(), 1000)
        }
        state.timer = setTimeout(() => void step(), 1000)
      } catch (error) {
        setNotice(errorMessage(error, STRINGS.errors.local.startHarnessLogin))
      }
    })

  const resume = async (id: string): Promise<boolean> => {
    if (api === undefined || busy) return false
    setBusyLabel(STRINGS.works.localWorkspace.resumingSession(id.slice(0, 8)))
    try {
      requireSuccess(await api.resume(id))
      setActiveIds((current) => new Set(current).add(id))
      setNotice('')
      return true
    } catch (error) {
      setNotice(errorMessage(error, STRINGS.errors.local.resumeSession))
      return false
    } finally {
      setBusyLabel(null)
    }
  }

  const release = (id: string) =>
    mutate(STRINGS.works.localWorkspace.stoppingSession(id.slice(0, 8)), async () => {
      if (api === undefined) return
      try {
        requireSuccess(await api.release(id))
        setActiveIds((current) => {
          const next = new Set(current)
          next.delete(id)
          return next
        })
        setNotice('')
      } catch (error) {
        setNotice(errorMessage(error, STRINGS.errors.local.stopSession))
      }
    })

  const markSessionActive = useCallback((id: string) => {
    setActiveIds((current) => new Set(current).add(id))
    setSelectedId(id)
    setNavCollapsed(true)
  }, [])

  return {
    apiAvailable: api !== undefined,
    harnesses,
    settings,
    savingTheme,
    sessions,
    harness,
    setHarness,
    panel,
    setPanel,
    navCollapsed,
    setNavCollapsed,
    notice,
    setNotice,
    loginStatus,
    setLoginStatus,
    selectedId,
    setSelectedId,
    sessionQuery,
    setSessionQuery,
    activeIds,
    busy,
    busyLabel,
    attention,
    refresh,
    chooseTheme,
    create,
    startLogin,
    stopLoginPoll,
    resume,
    release,
    markSessionActive,
  }
}
