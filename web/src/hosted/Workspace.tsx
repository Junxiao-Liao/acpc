import { useCallback, useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import { catalog, createChat, createProject, createSecret, logout, HostedError } from './api'
import { Conversation } from './Conversation'
import { Sidebar } from './Sidebar'
import { useHosted } from './store'
import type { Chat, Project } from './types'

export function Workspace() {
  const identity = useHosted((state) => state.identity)
  const active = useHosted((state) => state.active)
  const select = useHosted((state) => state.select)
  const setIdentity = useHosted((state) => state.setIdentity)
  const [projects, setProjects] = useState<Project[] | null>(null)
  const [chats, setChats] = useState<Chat[] | null>(null)
  const [catalogNotice, setCatalogNotice] = useState<string | null>(null)
  const [panel, setPanel] = useState<'project' | 'chat' | null>(null)
  const [secret, setSecret] = useState<{ kind: 'secret'; id: string; title: string } | null>(null)
  const [collapsed, setCollapsed] = useState(false)
  const [signingOut, setSigningOut] = useState(false)
  const [pending, setPending] = useState(false)
  const pendingRef = useRef(false)
  const lifetime = useRef<AbortController | null>(null)

  const email = identity?.email ?? ''

  useEffect(() => {
    const controller = new AbortController()
    lifetime.current = controller
    const load = async () => {
      try {
        const [projectList, chatList] = await Promise.all([
          catalog<Project>('/api/cloud/projects', controller.signal),
          catalog<Chat>('/api/cloud/chats', controller.signal),
        ])
        if (controller.signal.aborted) return
        setProjects(projectList)
        setChats(chatList)
        setCatalogNotice(null)
      } catch (error) {
        if (controller.signal.aborted) return
        if (error instanceof HostedError && error.status === 401) {
          setIdentity(null)
          return
        }
        if (error instanceof HostedError && error.status === 404) setCatalogNotice('Hosted catalog unavailable.')
        else setCatalogNotice('Could not load the catalog.')
      }
    }
    void load()
    return () => {
      if (lifetime.current === controller) lifetime.current = null
      controller.abort()
    }
  }, [email, setIdentity])

  const reload = useCallback(async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted) return
    try {
      const [projectList, chatList] = await Promise.all([
        catalog<Project>('/api/cloud/projects', signal),
        catalog<Chat>('/api/cloud/chats', signal),
      ])
      if (signal.aborted) return
      setProjects(projectList)
      setChats(chatList)
      setCatalogNotice(null)
    } catch (error) {
      if (signal.aborted) return
      if (error instanceof HostedError && error.status === 401) {
        setIdentity(null)
        return
      }
      setCatalogNotice('Could not load the catalog.')
    }
  }, [setIdentity])

  const secretClosed = useCallback(
    (id: string) => {
      setSecret((current) => (current?.id === id ? null : current))
      const current = useHosted.getState().active
      if (current?.kind === 'secret' && current.id === id) select(null)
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
    try {
      if (title === '') return
      await createProject(title, instructions, signal)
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
          <button type="button" className="quiet-button" disabled={pending || secret !== null} onClick={() => void startSecret()}>
            New Secret Chat
          </button>
          <button type="button" className="quiet-button" onClick={() => void reload()}>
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
      {catalogNotice !== null && (
        <p role="status" className="catalog-notice">
          {catalogNotice}
        </p>
      )}
      <div className="workspace-body">
        <Sidebar
          projects={projects ?? []}
          chats={chats ?? []}
          active={active}
          secret={secret}
          collapsed={collapsed}
          onToggle={() => setCollapsed(!collapsed)}
          onSelect={(conversation) => select(conversation)}
        />
        <main className="workspace-main">
          {active === null ? (
            <div className="empty-state">
              <p>Select a conversation from the ledger, or begin a new one.</p>
            </div>
          ) : (
            <Conversation key={`${active.kind}-${active.id}`} selection={active} onClosed={secretClosed} />
          )}
        </main>
      </div>
    </div>
  )
}
