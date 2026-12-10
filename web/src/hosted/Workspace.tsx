import { useCallback, useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import {
  createChat,
  createHostedWork,
  createProject,
  createSecret,
  fetchVapidKey,
  listWorks,
  logout,
  HostedError,
} from './api'
import { Conversation } from './Conversation'
import { ProjectInspector } from './ProjectInspector'
import { pushCapable, subscribePush, unsubscribePush } from './push'
import { Sidebar } from './Sidebar'
import { useHosted } from './store'
import type { Project, RemoteWorkSummary } from './types'
import { useCatalog } from './useCatalog'

export function Workspace() {
  const active = useHosted((state) => state.active)
  const select = useHosted((state) => state.select)
  const setIdentity = useHosted((state) => state.setIdentity)
  const { projects, chats, catalogNotice, setCatalogNotice, reload, lifetime } = useCatalog(setIdentity)
  const [works, setWorks] = useState<RemoteWorkSummary[]>([])
  const [panel, setPanel] = useState<'project' | 'chat' | null>(null)
  const [inspectingProject, setInspectingProject] = useState<Project | null>(null)
  const [secret, setSecret] = useState<{ kind: 'secret'; id: string; title: string } | null>(null)
  const [collapsed, setCollapsed] = useState(false)
  const [signingOut, setSigningOut] = useState(false)
  const [pending, setPending] = useState(false)
  const [pushAvailable, setPushAvailable] = useState(false)
  const [pushEnabled, setPushEnabled] = useState(false)
  const pendingRef = useRef(false)

  const refreshWorks = useCallback(async () => {
    const signal = lifetime.current?.signal
    try {
      const items = await listWorks(signal)
      if (!signal?.aborted && Array.isArray(items)) setWorks(items)
    } catch {
      if (!signal?.aborted) setWorks([])
    }
  }, [lifetime])

  useEffect(() => {
    void refreshWorks()
    const timer = window.setInterval(() => {
      void refreshWorks()
    }, 5000)
    return () => window.clearInterval(timer)
  }, [refreshWorks])

  useEffect(() => {
    if (!pushCapable()) return
    const controller = new AbortController()
    void fetchVapidKey(controller.signal)
      .then(() => {
        if (!controller.signal.aborted) setPushAvailable(true)
      })
      .catch(() => {})
    return () => controller.abort()
  }, [])

  const conversationClosed = useCallback(
    (id: string) => {
      setSecret((current) => (current?.id === id ? null : current))
      setWorks((current) => current.filter((item) => item.id !== id))
      const current = useHosted.getState().active
      if (current !== null && current.id === id) select(null)
    },
    [select],
  )

  const beginPending = (): boolean => {
    if (pendingRef.current) return false
    pendingRef.current = true
    setPending(true)
    return true
  }

  const endPending = () => {
    pendingRef.current = false
    setPending(false)
  }

  const actionFailure = (error: unknown, fallback: string, signal: AbortSignal) => {
    if (signal.aborted) return
    if (error instanceof HostedError && error.status === 401) {
      setIdentity(null)
      return
    }
    if (error instanceof HostedError && error.status === 404) setCatalogNotice('Feature unavailable on this host.')
    else setCatalogNotice(fallback)
  }

  const signOut = async () => {
    if (signingOut) return
    setSigningOut(true)
    const signal = lifetime.current?.signal
    try {
      await logout(signal)
      if (signal?.aborted) return
      setIdentity(null)
    } catch (error) {
      if (signal?.aborted) return
      if (error instanceof HostedError && error.status === 401) setIdentity(null)
      else setCatalogNotice('Could not sign out. Try again.')
    } finally {
      if (!signal?.aborted) setSigningOut(false)
    }
  }

  const submitProject = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    const form = new FormData(event.currentTarget)
    const title = String(form.get('title') ?? '').trim()
    const instructions = String(form.get('instructions') ?? '')
    const defaultHarness = String(form.get('default_harness') ?? '').trim()
    const defaultModel = String(form.get('default_model') ?? '').trim()
    try {
      if (title === '') return
      await createProject(
        title,
        instructions,
        {
          default_harness: defaultHarness || undefined,
          default_model: defaultModel || undefined,
        },
        signal,
      )
      if (signal.aborted) return
      setPanel(null)
      await reload()
    } catch (error) {
      actionFailure(error, 'Could not create the project.', signal)
    } finally {
      endPending()
    }
  }

  const submitChat = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    const form = new FormData(event.currentTarget)
    const title = String(form.get('title') ?? '').trim()
    const project = String(form.get('project') ?? '')
    try {
      if (title === '') return
      const created = await createChat(title, project === '' ? null : project, signal)
      if (signal.aborted) return
      setPanel(null)
      await reload()
      if (signal.aborted) return
      select({ kind: 'cloud', id: created.id, title })
    } catch (error) {
      actionFailure(error, 'Could not create the chat.', signal)
    } finally {
      endPending()
    }
  }

  const startSecret = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || secret !== null || !beginPending()) return
    try {
      const created = await createSecret(signal)
      if (signal.aborted) return
      const conversation = { kind: 'secret' as const, id: created.id, title: 'Secret chat' }
      setSecret(conversation)
      select(conversation)
    } catch (error) {
      actionFailure(error, 'Could not create the secret chat.', signal)
    } finally {
      endPending()
    }
  }

  const startHostedWork = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    try {
      const created = await createHostedWork('Hosted Agentic Work', signal)
      if (signal.aborted) return
      await refreshWorks()
      select({
        kind: 'work',
        id: created.id,
        title: created.title,
        origin: created.origin,
        harness: created.harness,
        cwd: created.cwd,
      })
    } catch (error) {
      actionFailure(error, 'Could not start a hosted work.', signal)
    } finally {
      endPending()
    }
  }

  const togglePush = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    try {
      if (pushEnabled) {
        await unsubscribePush(signal)
        setPushEnabled(false)
        setCatalogNotice('Push alerts disabled.')
      } else {
        const subscribed = await subscribePush(signal)
        setPushEnabled(subscribed)
        setCatalogNotice(subscribed ? 'Push alerts enabled for pending approvals.' : 'Notification permission was not granted.')
      }
    } catch {
      setCatalogNotice('Could not update push notifications.')
    } finally {
      endPending()
    }
  }

  const refreshAll = async () => {
    await Promise.all([reload(), refreshWorks()])
  }

  return (
    <div className="workspace">
      <header className="topbar">
        <div className="topbar-brand">
          <span className="brand-mark">acpc</span>
          <span className="brand-note">field station</span>
        </div>
        <div className="topbar-actions">
          <button type="button" className="quiet-button" disabled={pending} onClick={() => setPanel(panel === 'project' ? null : 'project')}>
            New project
          </button>
          <button type="button" className="quiet-button" disabled={pending} onClick={() => setPanel(panel === 'chat' ? null : 'chat')}>
            New chat
          </button>
          <button type="button" className="quiet-button" disabled={pending} onClick={() => void startHostedWork()}>
            New Hosted Work
          </button>
          <button type="button" className="quiet-button" disabled={pending || secret !== null} onClick={() => void startSecret()}>
            New Secret Chat
          </button>
          {pushAvailable && (
            <button type="button" className="quiet-button" disabled={pending} onClick={() => void togglePush()}>
              {pushEnabled ? 'Disable alerts' : 'Enable alerts'}
            </button>
          )}
          <button type="button" className="quiet-button" onClick={() => void refreshAll()}>
            Refresh catalog
          </button>
          <button type="button" onClick={() => void signOut()} disabled={signingOut}>
            Sign out
          </button>
        </div>
      </header>
      {panel !== null && (
        <section className="create-panel" aria-label={panel === 'project' ? 'New project' : 'New chat'}>
          {panel === 'project' ? (
            <form onSubmit={submitProject} className="create-form">
              <label htmlFor="project-title">Project title</label>
              <input id="project-title" name="title" type="text" maxLength={200} required />
              <label htmlFor="project-instructions">Instructions</label>
              <textarea id="project-instructions" name="instructions" rows={3} maxLength={3000} />
              <label htmlFor="project-default-harness">Default harness (optional)</label>
              <input id="project-default-harness" name="default_harness" type="text" maxLength={120} />
              <label htmlFor="project-default-model">Default model (optional)</label>
              <input id="project-default-model" name="default_model" type="text" maxLength={120} />
              <button type="submit" disabled={pending}>Create project</button>
            </form>
          ) : (
            <form onSubmit={submitChat} className="create-form">
              <label htmlFor="chat-title">Chat title</label>
              <input id="chat-title" name="title" type="text" maxLength={200} required />
              <label htmlFor="chat-project">Project</label>
              <select id="chat-project" name="project" defaultValue="">
                <option value="">No project</option>
                {(projects ?? []).map((project) => (
                  <option key={project.id} value={project.id}>
                    {project.title}
                  </option>
                ))}
              </select>
              <button type="submit" disabled={pending}>Create chat</button>
            </form>
          )}
        </section>
      )}
      {inspectingProject !== null && (
        <ProjectInspector
          project={inspectingProject}
          onUpdated={reload}
          onClose={() => setInspectingProject(null)}
        />
      )}
      {catalogNotice !== null && (
        <p role="status" className="catalog-notice">
          {catalogNotice}
        </p>
      )}
      <div className="workspace-body">
        <Sidebar
          projects={projects ?? []}
          chats={chats ?? []}
          works={works}
          active={active}
          secret={secret}
          collapsed={collapsed}
          onToggle={() => setCollapsed(!collapsed)}
          onSelect={(conversation) => select(conversation)}
          onInspectProject={(project) => setInspectingProject(project)}
        />
        <main className="workspace-main">
          {active === null ? (
            <div className="empty-state">
              <p>Select a conversation from the ledger, or begin a new one.</p>
            </div>
          ) : (
            <Conversation key={`${active.kind}-${active.id}`} selection={active} onClosed={conversationClosed} />
          )}
        </main>
      </div>
    </div>
  )
}
