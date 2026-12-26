import { useCallback, useEffect, useMemo, useState } from 'react'

import { problemOfMessage } from '../../features/home/firstMessage'
import type { Route } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { useToast } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import { useBackgroundSessions } from './useBackgroundSessions'
import { useLocalAttention } from './useLocalAttention'
import { useLocalEntries } from './useLocalEntries'
import { useLocalSessionActions } from './useLocalSessionActions'
import { useLocalTheme } from './useLocalTheme'
import { useLocalWorkspaceData } from './useLocalWorkspaceData'
import { useStartedTitles } from './useStartedTitles'

const openSession = (id: string) => goTo({ page: 'session', id })

function useWorkspaceFolder(api: typeof window.acpcLocal): string | null {
  const [folder, setFolder] = useState<string | null>(null)
  useEffect(() => {
    let current = true
    void api?.workspaceFolder?.().then(
      (value) => {
        if (current && typeof value === 'string') setFolder(value)
      },
      () => {},
    )
    return () => {
      current = false
    }
  }, [api])
  return folder
}

export function useLocalWorkspace(route: Route) {
  const api = window.acpcLocal
  const report = useToast()
  const data = useLocalWorkspaceData(api, report)
  const { activeIds, refresh, markActive } = data
  const { sessions, nameStarted } = useStartedTitles(data.sessions)
  const problem = useMemo(
    () =>
      data.failed && sessions === null
        ? { text: STRINGS.works.localWorkspace.unreachable, retry: () => void refresh() }
        : undefined,
    [data.failed, sessions, refresh],
  )
  const [theme, setTheme] = useLocalTheme(api, data.settings, data.setSettings, report)
  const folder = useWorkspaceFolder(api)
  const actions = useLocalSessionActions({ api, markActive, refresh, report })
  const attention = useLocalAttention({ api, sessions, openSession, report })
  const { refreshAttention } = attention
  const selectedId = route.page === 'session' ? route.id : null
  useBackgroundSessions({
    api,
    activeIds,
    selectedId,
    onDecision: useCallback(() => void refreshAttention(), [refreshAttention]),
    onFinished: useCallback(() => void refresh(), [refresh]),
  })
  const { entries, groups } = useLocalEntries(sessions, activeIds, attention.items)

  const startFailed = useCallback(
    (firstMessage: string, problem: string) =>
      report(problemOfMessage(firstMessage, problem), 'error'),
    [report],
  )
  const started = useCallback(
    (id: string, firstMessage: string, problem: string | null, shown: boolean) => {
      if (problem === null || !shown) nameStarted(id, firstMessage)
      if (problem !== null && shown) report(problem, 'error')
      if (problem !== null && !shown) startFailed(firstMessage, problem)
      markActive(id, true)
      if (shown) openSession(id)
      void refresh()
    },
    [markActive, nameStarted, refresh, report, startFailed],
  )

  return {
    api,
    ...data,
    sessions,
    ...actions,
    problem,
    theme,
    setTheme,
    folder,
    attention,
    entries,
    groups,
    selectedId,
    report,
    started,
    startFailed,
  }
}

export type LocalWorkspaceState = ReturnType<typeof useLocalWorkspace>
