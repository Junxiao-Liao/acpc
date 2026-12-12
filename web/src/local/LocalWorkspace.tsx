import { useCallback, useEffect, useState } from 'react'

import type {
  CloudCacheSnapshot,
  FusionProfile,
  Harness,
  LocalSettings,
  LoginStatus,
  Summary,
} from './api'
import { requireData, requireSuccess } from './api'
import { FusionPanel } from './FusionPanel'
import { HarnessesPanel } from './HarnessesPanel'
import { LocalConversation } from './LocalConversation'

type ActivePanel = 'none' | 'harnesses' | 'fusion'

export function LocalWorkspace() {
  const api = window.acpcLocal
  const [harnesses, setHarnesses] = useState<Harness[] | null>(null)
  const [settings, setSettings] = useState<LocalSettings | null>(null)
  const [profiles, setProfiles] = useState<FusionProfile[]>([])
  const [sessions, setSessions] = useState<Summary[] | null>(null)
  const [cloudCache, setCloudCache] = useState<CloudCacheSnapshot | null>(null)
  const [harness, setHarness] = useState('')
  const [panel, setPanel] = useState<ActivePanel>('none')
  const [notice, setNotice] = useState('')
  const [loginStatus, setLoginStatus] = useState<LoginStatus | null>(null)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [activeIds, setActiveIds] = useState<ReadonlySet<string>>(new Set())
  const [busy, setBusy] = useState(false)

  const refresh = useCallback(async () => {
    if (api === undefined) return
    try {
      const [harnessReply, settingsReply, profilesReply, sessionReply, cached] = await Promise.all([
        api.harnesses(),
        api.settings(),
        api.profiles(),
        api.sessions(),
        api.cloudCache().catch(() => null),
      ])
      const harnessList = requireData(requireSuccess(harnessReply))
      const loadedSettings = requireData(requireSuccess(settingsReply))
      const loadedProfiles = requireData(requireSuccess(profilesReply))
      const sessionList = requireData(requireSuccess(sessionReply))
      setHarnesses(harnessList)
      setSettings(loadedSettings)
      setProfiles(loadedProfiles)
      setSessions(sessionList)
      setCloudCache(cached)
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
    } catch {
      setNotice('Could not load the local catalog.')
    }
  }, [api])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const mutate = async (action: () => Promise<void>) => {
    if (busy) return
    setBusy(true)
    try {
      await action()
    } finally {
      setBusy(false)
    }
  }

  const create = () =>
    mutate(async () => {
      if (api === undefined || harness === '') return
      try {
        const created = requireData(requireSuccess(await api.create(harness)))
        setActiveIds((current) => new Set(current).add(created.id))
        setSelectedId(created.id)
        setPanel('none')
        await refresh()
      } catch {
        setNotice('Could not start the session.')
      }
    })

  const startLogin = () =>
    mutate(async () => {
      if (api === undefined || harness === '') return
      try {
        const reply = await api.startLogin(harness)
        if (reply.status === 404) {
          setNotice(`No login command is configured for ${harness}.`)
          return
        }
        const started = requireData(requireSuccess(reply))
        setLoginStatus(started.status)
        const poll = async (attemptId: string) => {
          for (let i = 0; i < 60; i += 1) {
            await new Promise((resolve) => window.setTimeout(resolve, 1000))
            const next = await api.pollLogin(harness, attemptId)
            if (next.status !== 200 || next.data === null) return
            setLoginStatus(next.data.status)
            if (next.data.status.state === 'succeeded' || next.data.status.state === 'failed') return
          }
        }
        void poll(started.attempt_id)
      } catch {
        setNotice('Could not start harness login.')
      }
    })

  const resume = (id: string) =>
    mutate(async () => {
      if (api === undefined) return
      try {
        requireSuccess(await api.resume(id))
        setActiveIds((current) => new Set(current).add(id))
        setNotice('')
      } catch {
        setNotice('Could not resume the session.')
      }
    })

  const release = (id: string) =>
    mutate(async () => {
      if (api === undefined) return
      try {
        requireSuccess(await api.release(id))
        setActiveIds((current) => {
          const next = new Set(current)
          next.delete(id)
          return next
        })
        setNotice('')
      } catch {
        setNotice('Could not stop the session.')
      }
    })

  if (api === undefined) {
    return <p className="empty-state">Local mode is unavailable in this window.</p>
  }

  const tierBadge =
    settings?.tier_mode === 'three_tier'
      ? '3-tier Fusion'
      : settings?.tier_mode === 'two_tier'
        ? '2-tier Fusion'
        : '1-tier Solo'

  return (
    <div className="workspace">
      <header className="topbar">
        <div className="topbar-brand">
          <span className="brand-mark">acpc</span>
          <span>Local</span>
          <span className="work-chip">{tierBadge}</span>
        </div>
        <div className="topbar-actions">
          <button
            type="button"
            className="quiet-button"
            onClick={() => setPanel((current) => (current === 'fusion' ? 'none' : 'fusion'))}
          >
            Fusion / Model
          </button>
          <button
            type="button"
            className="quiet-button"
            onClick={() => setPanel((current) => (current === 'harnesses' ? 'none' : 'harnesses'))}
          >
            Harnesses
          </button>
          <button type="button" className="quiet-button" disabled={busy || harness === ''} onClick={() => void startLogin()}>
            Harness login
          </button>
        </div>
      </header>
      {panel === 'harnesses' && (
        <HarnessesPanel
          harnesses={harnesses ?? []}
          onChanged={refresh}
          onClose={() => setPanel('none')}
        />
      )}
      {panel === 'fusion' && settings !== null && (
        <FusionPanel
          harnesses={harnesses ?? []}
          settings={settings}
          profiles={profiles}
          onSaved={refresh}
          onClose={() => setPanel('none')}
        />
      )}
      {loginStatus !== null && (
        <section className="create-panel" aria-label="Harness login status">
          <div className="panel-header-row">
            <strong>Harness login ({harness})</strong>
            <button type="button" className="quiet-button" onClick={() => setLoginStatus(null)}>
              Close
            </button>
          </div>
          {loginStatus.state === 'pending' && <p>Starting login flow...</p>}
          {loginStatus.state === 'awaiting_user' && (
            <div>
              {loginStatus.url && <p>URL: <code>{loginStatus.url}</code></p>}
              {loginStatus.code && <p>Code: <strong>{loginStatus.code}</strong></p>}
              <p className="muted-block">{loginStatus.message}</p>
            </div>
          )}
          {(loginStatus.state === 'succeeded' || loginStatus.state === 'failed') && <p>{loginStatus.message}</p>}
        </section>
      )}
      {notice !== '' && (
        <p className="catalog-notice" role="status">
          {notice}
        </p>
      )}
      <div className="workspace-body">
        <aside className="sidebar">
          <div className="nav-group">
            <label htmlFor="harness">Harness</label>
            <select id="harness" value={harness} disabled={busy || harnesses === null} onChange={(event) => setHarness(event.currentTarget.value)}>
              {(harnesses ?? []).map((item) => (
                <option key={item.id} value={item.id}>
                  {item.id}
                </option>
              ))}
            </select>
            <button type="button" disabled={busy || harness === ''} onClick={() => void create()}>
              New session
            </button>
            <button type="button" className="quiet-button" disabled={busy} onClick={() => void refresh()}>
              Refresh sessions
            </button>
          </div>
          <ul className="nav-list">
            {(sessions ?? []).map((item) => (
              <li key={item.id}>
                <button
                  type="button"
                  className="nav-chat"
                  aria-label={'Saved session ' + item.id}
                  aria-current={selectedId === item.id ? 'true' : undefined}
                  onClick={() => setSelectedId(item.id)}
                >
                  {item.id.slice(0, 8)} {item.cwd}
                </button>
              </li>
            ))}
          </ul>
          {cloudCache !== null && cloudCache.chats.length > 0 && (
            <section className="nav-group" aria-label="Cached cloud chats">
              <h3 className="nav-project">Cloud Cache ({cloudCache.chats.length})</h3>
              <ul className="nav-list">
                {cloudCache.chats.slice(0, 10).map((chat) => (
                  <li key={chat.id} className="muted-block">{chat.title}</li>
                ))}
              </ul>
            </section>
          )}
        </aside>
        <main className="workspace-main">
          {selectedId === null ? (
            <p className="empty-state">Choose a saved session, configure Harnesses/Fusion above, or start a new session.</p>
          ) : (
            <LocalConversation
              key={selectedId}
              id={selectedId}
              active={activeIds.has(selectedId)}
              busy={busy}
              harnesses={harnesses ?? []}
              onResume={() => void resume(selectedId)}
              onRelease={() => void release(selectedId)}
            />
          )}
        </main>
      </div>
    </div>
  )
}
