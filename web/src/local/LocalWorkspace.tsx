import { useCallback, useEffect, useState } from 'react'

import type { Harness, Summary } from './api'
import { requireData, requireSuccess } from './api'
import { LocalConversation } from './LocalConversation'

export function LocalWorkspace() {
  const api = window.acpcLocal
  const [harnesses, setHarnesses] = useState<Harness[] | null>(null)
  const [sessions, setSessions] = useState<Summary[] | null>(null)
  const [harness, setHarness] = useState('')
  const [notice, setNotice] = useState('')
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [activeIds, setActiveIds] = useState<ReadonlySet<string>>(new Set())
  const [busy, setBusy] = useState(false)

  const refresh = useCallback(async () => {
    if (api === undefined) return
    try {
      const [harnessReply, sessionReply] = await Promise.all([api.harnesses(), api.sessions()])
      const harnessList = requireData(requireSuccess(harnessReply))
      const sessionList = requireData(requireSuccess(sessionReply))
      setHarnesses(harnessList)
      setSessions(sessionList)
      setHarness((current) => (harnessList.some((item) => item.id === current) ? current : harnessList[0]?.id ?? ''))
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
        await refresh()
      } catch {
        setNotice('Could not start the session.')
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

  return (
    <div className="workspace">
      <header className="topbar">
        <div className="topbar-brand">
          <span className="brand-mark">acpc</span>
          <span>Local sessions</span>
        </div>
      </header>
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
        </aside>
        <main className="workspace-main">
          {selectedId === null ? (
            <p className="empty-state">Choose a saved session or start a new one.</p>
          ) : (
            <LocalConversation
              key={selectedId}
              id={selectedId}
              active={activeIds.has(selectedId)}
              busy={busy}
              onResume={() => void resume(selectedId)}
              onRelease={() => void release(selectedId)}
            />
          )}
        </main>
      </div>
    </div>
  )
}
