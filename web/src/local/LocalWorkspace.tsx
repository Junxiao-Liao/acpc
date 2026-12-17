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
      setNotice(errorMessage(error, 'Could not load the local catalog.'))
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
    } else setNotice('That request is no longer pending or was resolved elsewhere.')
  }, [refreshAttention, sessions])

  const openAttentionList = useCallback(async () => {
    const items = await refreshAttention()
    const reachable = items.filter((entry) => typeof entry.id === 'string' && sessions?.some((session) => session.id === entry.id))
    if (reachable.length === 0) {
      setNotice('There are no pending requests.')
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
      if (reply.status < 200 || reply.status >= 300) setNotice(reply.error ?? 'Could not save the theme preference.')
    }).catch(() => setNotice('Could not save the theme preference.')).finally(() => setSavingTheme(false))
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
    mutate(`Starting session with ${harness}...`, async () => {
      if (api === undefined || harness === '') return
      try {
        const created = requireData(requireSuccess(await api.create(harness)))
        setActiveIds((current) => new Set(current).add(created.id))
        setSelectedId(created.id)
        setNavCollapsed(true)
        setPanel('none')
        await refresh()
      } catch (error) {
        setNotice(errorMessage(error, 'Could not start the session.'))
      }
    })

  const startLogin = () =>
    mutate(`Starting login for ${harness}...`, async () => {
      if (api === undefined || harness === '') return
      stopLoginPoll()
      const targetHarness = harness
      try {
        const reply = await api.startLogin(targetHarness)
        if (reply.status === 404) {
          setNotice(`No login command is configured for ${targetHarness}.`)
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
        setNotice(errorMessage(error, 'Could not start harness login.'))
      }
    })

  const resume = async (id: string): Promise<boolean> => {
    if (api === undefined || busy) return false
    setBusyLabel(`Resuming session ${id.slice(0, 8)}...`)
    try {
      requireSuccess(await api.resume(id))
      setActiveIds((current) => new Set(current).add(id))
      setNotice('')
      return true
    } catch (error) {
      setNotice(errorMessage(error, 'Could not resume the session.'))
      return false
    } finally {
      setBusyLabel(null)
    }
  }

  const release = (id: string) =>
    mutate(`Stopping session ${id.slice(0, 8)}...`, async () => {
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
        setNotice(errorMessage(error, 'Could not stop the session.'))
      }
    })

  if (api === undefined) {
    return <p className="empty-state">Local mode is unavailable in this window.</p>
  }

  const tierBadge =
    settings?.tier_mode === 'three_tier'
      ? '3-tier'
      : settings?.tier_mode === 'two_tier'
        ? '2-tier'
        : '1-tier'

  const showStepper = panel !== 'none' || (harnesses !== null && harnesses.length === 0)

  return (
    <div className="workspace">
      <button
        type="button"
        className="nav-toggle"
        aria-expanded={!navCollapsed}
        aria-controls="local-sidebar"
        aria-label="Conversations"
        onClick={() => setNavCollapsed((current) => !current)}
      >
        <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden="true" focusable="false">
          <path d="M4 6h14M4 11h14M4 16h14" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
        </svg>
      </button>
      <header className="topbar">
        <div className="topbar-brand">
          <span className="brand-mark">acpc</span>
          <span>Local</span>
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
            Needs attention{attentionCount > 0 ? ` (${attentionCount})` : ''}
          </button>
          <MoreMenu label="Advanced setup">
            <button
              type="button"
              className={panel === 'harnesses' ? undefined : 'quiet-button'}
              onClick={() => setPanel((current) => (current === 'harnesses' ? 'none' : 'harnesses'))}
            >
              Harnesses
            </button>
            <button
              type="button"
              className={panel === 'tiers' ? undefined : 'quiet-button'}
              onClick={() => setPanel((current) => (current === 'tiers' ? 'none' : 'tiers'))}
            >
              Tiers
            </button>
            <button
              type="button"
              className={panel === 'models' ? undefined : 'quiet-button'}
              onClick={() => setPanel((current) => (current === 'models' ? 'none' : 'models'))}
            >
              Models
            </button>
            <button
              type="button"
              className="quiet-button"
              disabled={busy || harness === ''}
              onClick={() => void startLogin()}
            >
              Harness login
            </button>
          </MoreMenu>
        </div>
      </header>
      {showStepper && (
        <nav className="setup-stepper" aria-label="Setup steps">
          <button
            type="button"
            className={panel === 'harnesses' ? undefined : 'quiet-button'}
            onClick={() => setPanel('harnesses')}
          >
            1 · Harnesses ({harnesses?.length ?? 0})
          </button>
          <button
            type="button"
            className={panel === 'tiers' ? undefined : 'quiet-button'}
            disabled={(harnesses?.length ?? 0) === 0}
            onClick={() => setPanel('tiers')}
          >
            2 · Tiers ({tierBadge})
          </button>
          <button
            type="button"
            className={panel === 'models' ? undefined : 'quiet-button'}
            disabled={(harnesses?.length ?? 0) === 0}
            onClick={() => setPanel('models')}
          >
            3 · Models
          </button>
          {(harnesses?.length ?? 0) > 0 && (
            <button type="button" disabled={busy || harness === ''} onClick={() => void create()}>
              ▶ Start Session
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
        <section className="create-panel" aria-label="Harness login status">
          <div className="panel-header-row">
            <strong>Harness login ({harness})</strong>
            <button
              type="button"
              className="quiet-button"
              onClick={() => {
                stopLoginPoll()
                setLoginStatus(null)
              }}
            >
              Close
            </button>
          </div>
          {loginStatus.state === 'pending' && <p>Starting login flow...</p>}
          {loginStatus.state === 'awaiting_user' && (
            <div>
              {loginStatus.url && (
                <p>
                  URL: <code>{loginStatus.url}</code>
                </p>
              )}
              {loginStatus.code && (
                <p>
                  Code: <strong>{loginStatus.code}</strong>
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
        <section className="attention-chooser" aria-label="Pending requests">
          <div className="panel-header-row">
            <strong>Choose a request</strong>
            <button type="button" className="quiet-button" onClick={() => setAttentionChooserOpen(false)}>Close</button>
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
                {session.title ?? session.id.slice(0, 8)} · local · {item.type}
              </button>
            )
          })}
        </section>
      )}
      <div className="workspace-body">
        <aside id="local-sidebar" className={navCollapsed ? 'sidebar sidebar-collapsed' : 'sidebar'}>
          <div className="nav-group">
            <label htmlFor="harness">Harness</label>
            <select
              id="harness"
              value={harness}
              disabled={busy || harnesses === null}
              onChange={(event) => setHarness(event.currentTarget.value)}
            >
              {(harnesses ?? []).map((item) => (
                <option key={item.id} value={item.id}>
                  {item.id}
                  {item.default_model ? ` (${item.default_model})` : ''}
                </option>
              ))}
            </select>
            <button type="button" disabled={busy || harness === ''} onClick={() => {
              setAttentionFocus(null)
              setSelectedId(null)
              setNavCollapsed(true)
            }}>
              New chat
            </button>
            <button
              type="button"
              className="quiet-button"
              disabled={busy}
              onClick={() => void refresh()}
            >
              Refresh sessions
            </button>
            <button type="button" className="quiet-button" disabled={attentionCount === 0} onClick={() => void openAttentionList()}>
              Needs attention{attentionCount > 0 ? ` (${attentionCount})` : ''}
            </button>
          </div>
          <label htmlFor="session-search">Search sessions</label>
          <input
            id="session-search"
            type="search"
            value={sessionQuery}
            placeholder="Title, folder, or harness"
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
                    aria-label={'Saved session ' + item.id}
                    aria-current={selectedId === item.id ? 'true' : undefined}
                    onClick={() => {
                      setAttentionFocus(null)
                      setSelectedId(item.id)
                      setNavCollapsed(true)
                    }}
                  >
                    {live && <span className="session-dot" aria-label="active" />}
                    {item.title ?? item.id.slice(0, 8)} {item.cwd}{item.harness ? ` · ${item.harness}` : ''}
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
                Add a harness command or choose one from the registry in Advanced setup.
              </p>
            )
          ) : (
            <LocalConversation
              key={selectedId}
              id={selectedId}
              title={sessions?.find((item) => item.id === selectedId)?.title}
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
