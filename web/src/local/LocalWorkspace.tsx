import { useCallback, useEffect, useRef, useState } from 'react'

import type {
  Harness,
  LocalSettings,
  LoginStatus,
  Summary,
} from './api'
import { errorMessage, requireData, requireSuccess } from './api'
import { MoreMenu } from '../features/conversation/ReadingPane'
import { ThemeToggle } from '../features/appearance/ThemeToggle'
import { rememberTheme, storedTheme, themeChoice } from '../features/appearance/theme'
import { FusionPanel } from './FusionPanel'
import { HarnessesPanel } from './HarnessesPanel'
import { LocalConversation } from './LocalConversation'
import { LocalNewSession } from './LocalNewSession'
import { STRINGS } from '../strings'

type ActivePanel = 'none' | 'harnesses' | 'tiers' | 'models'

export function LocalWorkspace() {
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
  const [attentionCount, setAttentionCount] = useState(0)
  const [attentionItems, setAttentionItems] = useState<Array<{ type: string; kind?: string; id?: string; decision_id?: string }>>([])
  const [attentionChooserOpen, setAttentionChooserOpen] = useState(false)
  const [attentionFocus, setAttentionFocus] = useState<{ sessionId: string; decisionId: string } | null>(null)
  const [activeIds, setActiveIds] = useState<ReadonlySet<string>>(new Set())
  const [busyLabel, setBusyLabel] = useState<string | null>(null)
  const loginPollRef = useRef<{ cancelled: boolean; timer?: ReturnType<typeof setTimeout> }>({
    cancelled: false,
  })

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
        for (const s of sessionList) {
          if (s.active === true || (s.active === undefined && current.has(s.id))) {
            next.add(s.id)
          }
        }
        if (next.size === current.size && [...next].every((id) => current.has(id))) return current
        return next
      })
      const preferred =
        loadedSettings.lead_harness && harnessList.some((h) => h.id === loadedSettings.lead_harness)
          ? loadedSettings.lead_harness
          : harnessList[0]?.id ?? ''
      setHarness((current) =>
        harnessList.some((item) => item.id === current) ? current : preferred,
      )
      if (harnessList.length === 0) {
        setPanel('harnesses')
      }
      setNotice('')
    } catch (error) {
      setNotice(errorMessage(error, STRINGS.errors.local.catalogLoadFailed))
    }
  }, [api])

  const refreshAttention = useCallback(async (): Promise<Array<{ type: string; kind?: string; id?: string; decision_id?: string }>> => {
    if (api?.attention === undefined) return []
    try {
      const reply = await api.attention()
      if (reply.status === 200 && Array.isArray(reply.data)) {
        setAttentionCount(reply.data.length)
        setAttentionItems(reply.data)
        return reply.data
      }
    } catch {}
    return []
  }, [api])

  const openAttention = useCallback(async (decisionId?: string) => {
    const items = await refreshAttention()
    const reachable = items.filter((entry) => typeof entry.id === 'string' && sessions?.some((session) => session.id === entry.id))
    const item = decisionId === undefined
      ? reachable[0]
      : reachable.find((entry) => entry.decision_id === decisionId)
    if (item?.id !== undefined && typeof item.decision_id === 'string') {
      setAttentionFocus({ sessionId: item.id, decisionId: item.decision_id })
      setSelectedId(item.id)
      setAttentionChooserOpen(false)
      setNavCollapsed(true)
    } else setNotice(STRINGS.works.localWorkspace.requestNoLongerPending)
  }, [refreshAttention, sessions])

  const openAttentionList = useCallback(async () => {
    const items = await refreshAttention()
    const reachable = items.filter((entry) => typeof entry.id === 'string' && sessions?.some((session) => session.id === entry.id))
    if (reachable.length === 0) {
      setNotice(STRINGS.works.localWorkspace.noPendingRequests)
    } else if (reachable.length === 1) {
      void openAttention(reachable[0].decision_id)
    } else {
      setAttentionChooserOpen(true)
    }
  }, [refreshAttention, sessions, openAttention])

  useEffect(() => {
    void refresh()
    void refreshAttention()
  }, [refresh, refreshAttention])

  useEffect(() => {
    const update = () => void refreshAttention()
    const visible = () => {
      if (document.visibilityState === 'visible') update()
    }
    window.addEventListener('acpc-local-decisions', update)
    document.addEventListener('visibilitychange', visible)
    return () => {
      window.removeEventListener('acpc-local-decisions', update)
      document.removeEventListener('visibilitychange', visible)
    }
  }, [refreshAttention])

  useEffect(() => {
    if (api === undefined || typeof api.subscribeSession !== 'function') return
    const subscribeSession = api.subscribeSession
    let dead = false
    const subscriptions: Array<() => void> = []
    for (const id of activeIds) {
      if (id === selectedId) continue
      void api.history(id).then((reply) => {
        if (dead || reply.status < 200 || reply.status >= 300 || reply.data === null) return
        const unsubscribe = subscribeSession(
          id,
          reply.data.head,
          () => void refreshAttention(),
          () => {},
        )
        if (dead) unsubscribe()
        else subscriptions.push(unsubscribe)
      }).catch(() => {})
    }
    return () => {
      dead = true
      for (const unsubscribe of subscriptions.splice(0)) unsubscribe()
    }
  }, [api, activeIds, refreshAttention, selectedId])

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
            if (
              next.data.status.state === 'succeeded' ||
              next.data.status.state === 'failed'
            ) {
              return
            }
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

  if (api === undefined) {
    return <p className="empty-state">{STRINGS.works.localWorkspace.unavailable}</p>
  }

  const tierBadge =
    settings?.tier_mode === 'three_tier'
      ? STRINGS.common.tiers.three
      : settings?.tier_mode === 'two_tier'
        ? STRINGS.common.tiers.two
        : STRINGS.common.tiers.solo

  const showStepper = panel !== 'none' || (harnesses !== null && harnesses.length === 0)
  const selectedSession = sessions?.find((item) => item.id === selectedId)

  return (
    <div className="workspace">
      <button
        type="button"
        className="nav-toggle"
        aria-expanded={!navCollapsed}
        aria-controls="local-sidebar"
        aria-label={STRINGS.common.labels.conversations}
        onClick={() => setNavCollapsed((current) => !current)}
      >
        <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden="true" focusable="false">
          <path d="M4 6h14M4 11h14M4 16h14" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
        </svg>
      </button>
      <header className="topbar">
        <div className="topbar-brand">
          <span className="brand-mark">{STRINGS.common.brand}</span>
          <span>{STRINGS.works.localWorkspace.local}</span>
          <span className="work-chip">{tierBadge}</span>
          {busyLabel && <span className="muted-inline">{busyLabel}</span>}
        </div>
        <div className="topbar-actions">
          <ThemeToggle controlledChoice={settings === null ? storedTheme() : themeChoice(settings.theme)} onControlledChoice={chooseTheme} disabled={settings === null || savingTheme} />
          <button
            type="button"
            className="quiet-button"
            disabled={attentionCount === 0}
            onClick={() => void openAttentionList()}
          >
            {STRINGS.works.localWorkspace.needsAttentionCount(attentionCount)}
          </button>
          <MoreMenu label={STRINGS.works.localWorkspace.advancedSetup}>
            <button
              type="button"
              className={panel === 'harnesses' ? undefined : 'quiet-button'}
              onClick={() => setPanel((current) => (current === 'harnesses' ? 'none' : 'harnesses'))}
            >
              {STRINGS.works.localWorkspace.harnesses}
            </button>
            <button
              type="button"
              className={panel === 'tiers' ? undefined : 'quiet-button'}
              onClick={() => setPanel((current) => (current === 'tiers' ? 'none' : 'tiers'))}
            >
              {STRINGS.works.localWorkspace.tiers}
            </button>
            <button
              type="button"
              className={panel === 'models' ? undefined : 'quiet-button'}
              onClick={() => setPanel((current) => (current === 'models' ? 'none' : 'models'))}
            >
              {STRINGS.works.localWorkspace.models}
            </button>
            <button
              type="button"
              className="quiet-button"
              disabled={busy || harness === ''}
              onClick={() => void startLogin()}
            >
              {STRINGS.works.localWorkspace.harnessLogin}
            </button>
          </MoreMenu>
        </div>
      </header>
      {showStepper && (
        <nav className="setup-stepper" aria-label={STRINGS.works.localWorkspace.setupSteps}>
          <button
            type="button"
            className={panel === 'harnesses' ? undefined : 'quiet-button'}
            onClick={() => setPanel('harnesses')}
          >
            {STRINGS.works.localWorkspace.harnessesStep(harnesses?.length ?? 0)}
          </button>
          <button
            type="button"
            className={panel === 'tiers' ? undefined : 'quiet-button'}
            disabled={(harnesses?.length ?? 0) === 0}
            onClick={() => setPanel('tiers')}
          >
            {STRINGS.works.localWorkspace.tiersStep(tierBadge)}
          </button>
          <button
            type="button"
            className={panel === 'models' ? undefined : 'quiet-button'}
            disabled={(harnesses?.length ?? 0) === 0}
            onClick={() => setPanel('models')}
          >
            {STRINGS.works.localWorkspace.modelsStep}
          </button>
          {(harnesses?.length ?? 0) > 0 && (
            <button type="button" disabled={busy || harness === ''} onClick={() => void create()}>
              {STRINGS.works.localWorkspace.startSession}
            </button>
          )}
        </nav>
      )}
      {panel === 'harnesses' && (
        <HarnessesPanel
          harnesses={harnesses ?? []}
          onChanged={refresh}
          onClose={() => setPanel('none')}
          onNextStep={() => setPanel('tiers')}
          onStartSession={() => void create()}
        />
      )}
      {(panel === 'tiers' || panel === 'models') && settings !== null && (
        <FusionPanel
          harnesses={harnesses ?? []}
          settings={settings}
          initialTab={panel}
          onSaved={refresh}
          onClose={() => setPanel('none')}
          onStartSession={() => void create()}
        />
      )}
      {loginStatus !== null && (
        <section className="create-panel" aria-label={STRINGS.works.localWorkspace.loginStatus}>
          <div className="panel-header-row">
            <strong>{STRINGS.works.localWorkspace.loginTitle(harness)}</strong>
            <button
              type="button"
              className="quiet-button"
              onClick={() => {
                stopLoginPoll()
                setLoginStatus(null)
              }}
            >
              {STRINGS.common.actions.close}
            </button>
          </div>
          {loginStatus.state === 'pending' && <p>{STRINGS.works.localWorkspace.startingLoginFlow}</p>}
          {loginStatus.state === 'awaiting_user' && (
            <div>
              {loginStatus.url && (
                <p>
                  {STRINGS.works.localWorkspace.url} <code>{loginStatus.url}</code>
                </p>
              )}
              {loginStatus.code && (
                <p>
                  {STRINGS.works.localWorkspace.code} <strong>{loginStatus.code}</strong>
                </p>
              )}
              <p className="muted-block">{loginStatus.message}</p>
            </div>
          )}
          {(loginStatus.state === 'succeeded' || loginStatus.state === 'failed') && (
            <p>{loginStatus.message}</p>
          )}
        </section>
      )}
      {notice !== '' && (
        <p className="catalog-notice" role="status">
          {notice}
        </p>
      )}
      {attentionChooserOpen && attentionItems.length > 1 && (
        <section className="attention-chooser" aria-label={STRINGS.works.localWorkspace.pendingRequests}>
          <div className="panel-header-row">
            <strong>{STRINGS.works.localWorkspace.chooseRequest}</strong>
            <button type="button" className="quiet-button" onClick={() => setAttentionChooserOpen(false)}>{STRINGS.common.actions.close}</button>
          </div>
          {attentionItems.map((item) => {
            const session = sessions?.find((entry) => entry.id === item.id)
            if (session === undefined || typeof item.decision_id !== 'string') return null
            return (
              <button
                type="button"
                key={item.decision_id}
                className="attention-choice"
                onClick={() => void openAttention(item.decision_id)}
              >
                {STRINGS.works.localWorkspace.attentionChoice(session.title ?? session.id.slice(0, 8), item.type)}
              </button>
            )
          })}
        </section>
      )}
      <div className="workspace-body">
        <aside id="local-sidebar" className={navCollapsed ? 'sidebar sidebar-collapsed' : 'sidebar'}>
          <div className="nav-group">
            <label htmlFor="harness">{STRINGS.works.localWorkspace.harness}</label>
            <select
              id="harness"
              value={harness}
              disabled={busy || harnesses === null}
              onChange={(event) => setHarness(event.currentTarget.value)}
            >
              {(harnesses ?? []).map((item) => (
                <option key={item.id} value={item.id}>
                  {item.id}
                  {item.default_model ? STRINGS.works.localWorkspace.harnessModelSuffix(item.default_model) : ''}
                </option>
              ))}
            </select>
            <button type="button" disabled={busy || harness === ''} onClick={() => {
              setAttentionFocus(null)
              setSelectedId(null)
              setNavCollapsed(true)
            }}>
              {STRINGS.works.localWorkspace.newChat}
            </button>
            <button
              type="button"
              className="quiet-button"
              disabled={busy}
              onClick={() => void refresh()}
            >
              {STRINGS.works.localWorkspace.refreshSessions}
            </button>
            <button type="button" className="quiet-button" disabled={attentionCount === 0} onClick={() => void openAttentionList()}>
              {STRINGS.works.localWorkspace.needsAttentionCount(attentionCount)}
            </button>
          </div>
          <label htmlFor="session-search">{STRINGS.works.localWorkspace.searchSessions}</label>
          <input
            id="session-search"
            type="search"
            value={sessionQuery}
            placeholder={STRINGS.works.localWorkspace.searchPlaceholder}
            onChange={(event) => setSessionQuery(event.currentTarget.value)}
          />
          <ul className="nav-list">
            {(sessions ?? []).filter((item) => {
              const query = sessionQuery.trim().toLowerCase()
              if (query === '') return true
              return [item.title, item.cwd, item.harness, item.id].some((value) => value?.toLowerCase().includes(query))
            }).map((item) => {
              const live = activeIds.has(item.id)
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    className="nav-chat"
                    aria-label={STRINGS.works.localWorkspace.savedSessionAria(item.id)}
                    aria-current={selectedId === item.id ? 'true' : undefined}
                    onClick={() => {
                      setAttentionFocus(null)
                      setSelectedId(item.id)
                      setNavCollapsed(true)
                    }}
                  >
                    {live && <span className="session-dot" aria-label={STRINGS.works.localWorkspace.active} />}
                    {STRINGS.works.localWorkspace.sessionLabel(item.title ?? item.id.slice(0, 8), item.cwd, item.harness)}
                  </button>
                </li>
              )
            })}
          </ul>
        </aside>
        <main className="workspace-main">
          {selectedId === null ? (
            (harnesses?.length ?? 0) > 0 ? (
              <LocalNewSession
                key={harness}
                harness={harness}
                busy={busy}
                onStarted={(id) => {
                  setActiveIds((current) => new Set(current).add(id))
                  setSelectedId(id)
                  setNavCollapsed(true)
                }}
                onRefresh={refresh}
                onNotice={setNotice}
              />
            ) : (
              <p className="empty-state">
                {STRINGS.works.localWorkspace.emptyHarnesses}
              </p>
            )
          ) : (
            <LocalConversation
              key={selectedId}
              id={selectedId}
              title={selectedSession?.title}
              harnessSlug={selectedSession?.harness}
              active={activeIds.has(selectedId)}
              busy={busy}
              harnesses={harnesses ?? []}
              onResume={() => resume(selectedId)}
              onRelease={() => void release(selectedId)}
              focusDecisionId={attentionFocus?.sessionId === selectedId ? attentionFocus.decisionId : null}
              onDecisionFocusConsumed={() => setAttentionFocus(null)}
            />
          )}
        </main>
      </div>
    </div>
  )
}
