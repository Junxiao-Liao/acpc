import { useCallback, useState } from 'react'

import { useLocalAttention } from './useLocalAttention'
import { useLocalWorkspaceData } from './useLocalWorkspaceData'
import { useLocalLogin } from './useLocalLogin'
import { useLocalSessionActions } from './useLocalSessionActions'

export type { ActivePanel } from './useLocalWorkspaceData'

export function useLocalWorkspace() {
  const api = window.acpcLocal
  const [navCollapsed, setNavCollapsed] = useState(true)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [sessionQuery, setSessionQuery] = useState('')
  const [busyLabel, setBusyLabel] = useState<string | null>(null)
  const busy = busyLabel !== null
  const {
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
  } = useLocalWorkspaceData(api)

  const mutate = async (label: string, action: () => Promise<void>) => {
    if (busy) return
    setBusyLabel(label)
    try {
      await action()
    } finally {
      setBusyLabel(null)
    }
  }

  const {
    loginStatus,
    setLoginStatus,
    startLogin,
    stopLoginPoll,
  } = useLocalLogin({ api, harness, mutate, setNotice })
  const {
    create,
    resume,
    release,
    markSessionActive,
  } = useLocalSessionActions({
    api,
    harness,
    busy,
    mutate,
    refresh,
    setNotice,
    setBusyLabel,
    setActiveIds,
    setSelectedId,
    setNavCollapsed,
    setPanel,
  })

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
