import { useMemo, useState } from 'react'
import type { ReactNode } from 'react'

import type { Chat, Conversation, Project, RemoteWorkSummary } from '../types'
import { ThemeToggle } from '../../features/appearance/ThemeToggle'
import { STRINGS } from '../../strings'

type SidebarProps = {
  projects: Project[]
  chats: Chat[]
  projectChatMore: Record<string, boolean>
  hasMoreProjects: boolean
  hasMoreChats: boolean
  staleOlder: boolean
  works: RemoteWorkSummary[]
  active: Conversation | null
  secret: Conversation | null
  collapsed: boolean
  onSelect: (conversation: Conversation) => void
  onInspectProject: (project: Project) => void
  onLoadProjectChats: (projectId: string, reset?: boolean) => void
  onLoadMoreProjects: () => void
  onLoadMoreChats: () => void
  onToggle: () => void
  onNewChat: () => void
  onSignOut: () => void
  signingOut: boolean
  attentionCount: number
  onOpenAttention: () => void
  actions?: ReactNode
}

export function Sidebar({
  projects,
  chats,
  projectChatMore,
  hasMoreProjects,
  hasMoreChats,
  staleOlder,
  works,
  active,
  secret,
  collapsed,
  onSelect,
  onInspectProject,
  onLoadProjectChats,
  onLoadMoreProjects,
  onLoadMoreChats,
  onToggle,
  onNewChat,
  onSignOut,
  signingOut,
  attentionCount,
  onOpenAttention,
  actions,
}: SidebarProps) {
  const [expandedProjects, setExpandedProjects] = useState<ReadonlySet<string>>(new Set())
  const closeOnPhone = () => {
    if (window.matchMedia('(max-width: 850px)').matches) onToggle()
  }
  const toggleProject = (projectId: string) => {
    const next = new Set(expandedProjects)
    if (next.has(projectId)) next.delete(projectId)
    else {
      next.add(projectId)
      onLoadProjectChats(projectId, true)
    }
    setExpandedProjects(next)
  }
  const chatButton = (chat: Conversation, badge?: string) => (
    <li key={`${chat.kind}-${chat.id}`}>
      <button
        type="button"
        className="nav-chat"
        aria-current={active !== null && active.id === chat.id && active.kind === chat.kind ? 'true' : undefined}
        onClick={() => { onSelect(chat); closeOnPhone() }}
      >
        <span>{chat.title}</span>
        {badge !== undefined && <span className="nav-badge">{badge}</span>}
      </button>
    </li>
  )

  const grouped = useMemo(() => {
    const byProject = new Map<string, typeof chats>()
    for (const chat of chats) {
      if (chat.project_id === null) continue
      const members = byProject.get(chat.project_id) ?? []
      members.push(chat)
      byProject.set(chat.project_id, members)
    }
    return projects.map((project) => ({ project, chats: byProject.get(project.id) ?? [] }))
  }, [projects, chats])
  const standalone = useMemo(() => {
    const knownProjects = new Set(projects.map((project) => project.id))
    return chats.filter((chat) => chat.project_id === null || !knownProjects.has(chat.project_id))
  }, [projects, chats])

  return (
    <>
      <button type="button" className="nav-toggle" aria-label={STRINGS.works.sidebar.conversations} aria-expanded={!collapsed} onClick={onToggle}>
        <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden="true" focusable="false">
          <path d="M4 6h14M4 11h14M4 16h14" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
        </svg>
      </button>
      <nav className={collapsed ? 'sidebar sidebar-collapsed' : 'sidebar'} aria-label={STRINGS.works.sidebar.conversations}>
        <div className="sidebar-head">
          <span className="brand-mark">{STRINGS.common.brand}</span>
          <button type="button" className="new-chat-button" onClick={() => { onNewChat(); closeOnPhone() }}>
            {STRINGS.works.sidebar.newChat}
          </button>
          {attentionCount > 0 && (
            <button type="button" className="quiet-button" onClick={() => { onOpenAttention(); closeOnPhone() }}>
              {STRINGS.works.sidebar.needsAttentionCount(attentionCount)}
            </button>
          )}
        </div>
        {grouped.map(({ project, chats: members }) => (
          <section key={project.id} className="nav-group">
            <div className="nav-project-row">
              <button
                type="button"
                className="nav-project-edit"
                aria-expanded={expandedProjects.has(project.id)}
                onClick={() => toggleProject(project.id)}
              >
                {expandedProjects.has(project.id) ? STRINGS.works.sidebar.hide : STRINGS.works.sidebar.chats}
              </button>
              <h3 className="nav-project">{project.title}</h3>
              <button
                type="button"
                className="nav-project-edit"
                aria-label={STRINGS.works.sidebar.projectSettings(project.title)}
                onClick={() => { onInspectProject(project); closeOnPhone() }}
              >
                {STRINGS.works.sidebar.notes}
              </button>
            </div>
            {expandedProjects.has(project.id) && members.length > 0 && (
              <ul className="nav-list">
                {members.map((chat) => chatButton({ kind: 'cloud', id: chat.id, title: chat.title }))}
              </ul>
            )}
            {expandedProjects.has(project.id) && projectChatMore[project.id] === true && (
              <button type="button" className="quiet-button" onClick={() => onLoadProjectChats(project.id)}>
                {STRINGS.works.sidebar.loadProjectChats}
              </button>
            )}
          </section>
        ))}
        {standalone.length > 0 && (
          <section className="nav-group">
            <h3 className="nav-project">{STRINGS.works.sidebar.unfiled}</h3>
            <ul className="nav-list">
              {standalone.map((chat) => chatButton({ kind: 'cloud', id: chat.id, title: chat.title }))}
            </ul>
          </section>
        )}
        {hasMoreProjects && (
          <button type="button" className="quiet-button nav-load-more" onClick={onLoadMoreProjects}>
            {STRINGS.works.sidebar.loadOlderProjects}
          </button>
        )}
        {hasMoreChats && (
          <button type="button" className="quiet-button nav-load-more" onClick={onLoadMoreChats}>
            {staleOlder ? STRINGS.works.sidebar.loadOlderChatsStale : STRINGS.works.sidebar.loadOlderChats}
          </button>
        )}
        {works.length > 0 && (
          <section className="nav-group" aria-label={STRINGS.works.sidebar.liveAgenticWorks}>
            <h3 className="nav-project">{STRINGS.works.sidebar.agenticWorks}</h3>
            <ul className="nav-list">
              {works.map((work) =>
                chatButton(
                  {
                    kind: 'work',
                    id: work.id,
                    title: work.title,
                    origin: work.origin,
                    harness: work.harness,
                    cwd: work.cwd,
                    controls: work.controls,
                    bridge_capabilities: work.bridge_capabilities,
                  },
                  work.origin === 'local' ? STRINGS.works.sidebar.local : STRINGS.works.sidebar.hosted,
                ),
              )}
            </ul>
          </section>
        )}
        {secret !== null && (
          <section className="nav-group">
            <h3 className="nav-project">{STRINGS.works.sidebar.secret}</h3>
            <ul className="nav-list">{chatButton(secret)}</ul>
          </section>
        )}
        {actions !== undefined && <div className="sidebar-actions">{actions}</div>}
        <div className="sidebar-account">
          <ThemeToggle />
          <button type="button" className="quiet-button" onClick={onSignOut} disabled={signingOut}>
            {STRINGS.works.sidebar.signOut}
          </button>
        </div>
      </nav>
    </>
  )
}
