import { STRINGS } from '../../strings'
import type { Harness, Summary } from '../api'

type LocalSidebarProps = {
  collapsed: boolean
  harnesses: Harness[] | null
  harness: string
  setHarness: (value: string) => void
  busy: boolean
  attentionCount: number
  openAttentionList: () => Promise<void>
  refresh: () => Promise<void>
  openNewChat: () => void
  sessionQuery: string
  setSessionQuery: (value: string) => void
  sessions: Summary[] | null
  activeIds: ReadonlySet<string>
  selectedId: string | null
  selectSession: (id: string) => void
}

export function LocalSidebar({
  collapsed,
  harnesses,
  harness,
  setHarness,
  busy,
  attentionCount,
  openAttentionList,
  refresh,
  openNewChat,
  sessionQuery,
  setSessionQuery,
  sessions,
  activeIds,
  selectedId,
  selectSession,
}: LocalSidebarProps) {
  return (
    <aside id="local-sidebar" className={collapsed ? 'sidebar sidebar-collapsed' : 'sidebar'}>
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
              {item.default_model
                ? STRINGS.works.localWorkspace.harnessModelSuffix(item.default_model)
                : ''}
            </option>
          ))}
        </select>
        <button type="button" disabled={busy || harness === ''} onClick={openNewChat}>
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
        <button
          type="button"
          className="quiet-button"
          disabled={attentionCount === 0}
          onClick={() => void openAttentionList()}
        >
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
        {(sessions ?? [])
          .filter((item) => {
            const query = sessionQuery.trim().toLowerCase()
            if (query === '') return true
            return [item.title, item.cwd, item.harness, item.id].some((value) =>
              value?.toLowerCase().includes(query),
            )
          })
          .map((item) => {
            const live = activeIds.has(item.id)
            return (
              <li key={item.id}>
                <button
                  type="button"
                  className="nav-chat"
                  aria-label={STRINGS.works.localWorkspace.savedSessionAria(item.id)}
                  aria-current={selectedId === item.id ? 'true' : undefined}
                  onClick={() => selectSession(item.id)}
                >
                  {live && (
                    <span className="session-dot" title={STRINGS.works.localWorkspace.active} />
                  )}
                  {STRINGS.works.localWorkspace.sessionLabel(
                    item.title ?? item.id.slice(0, 8),
                    item.cwd,
                    item.harness,
                  )}
                </button>
              </li>
            )
          })}
      </ul>
    </aside>
  )
}
