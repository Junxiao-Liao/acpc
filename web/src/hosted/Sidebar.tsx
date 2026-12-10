import type { Chat, Conversation, Project, RemoteWorkSummary } from './types'

type SidebarProps = {
  projects: Project[]
  chats: Chat[]
  works: RemoteWorkSummary[]
  active: Conversation | null
  secret: Conversation | null
  collapsed: boolean
  onSelect: (conversation: Conversation) => void
  onInspectProject: (project: Project) => void
  onToggle: () => void
}

export function Sidebar({
  projects,
  chats,
  works,
  active,
  secret,
  collapsed,
  onSelect,
  onInspectProject,
  onToggle,
}: SidebarProps) {
  const chatButton = (chat: Conversation, badge?: string) => (
    <li key={`${chat.kind}-${chat.id}`}>
      <button
        type="button"
        className="nav-chat"
        aria-current={active !== null && active.id === chat.id && active.kind === chat.kind ? 'true' : undefined}
        onClick={() => onSelect(chat)}
      >
        <span>{chat.title}</span>
        {badge !== undefined && <span className="nav-badge">{badge}</span>}
      </button>
    </li>
  )

  const grouped = projects.map((project) => ({
    project,
    chats: chats.filter((chat) => chat.project_id === project.id),
  }))
  const standalone = chats.filter((chat) => chat.project_id === null)

  return (
    <>
      <button type="button" className="nav-toggle" aria-expanded={!collapsed} onClick={onToggle}>
        Conversations
      </button>
      <nav className={collapsed ? 'sidebar sidebar-collapsed' : 'sidebar'} aria-label="Conversations">
        {grouped.map(({ project, chats: members }) => (
          <section key={project.id} className="nav-group">
            <div className="nav-project-row">
              <h3 className="nav-project">{project.title}</h3>
              <button
                type="button"
                className="nav-project-edit"
                aria-label={`Project settings ${project.title}`}
                onClick={() => onInspectProject(project)}
              >
                Notes
              </button>
            </div>
            {members.length > 0 && (
              <ul className="nav-list">
                {members.map((chat) => chatButton({ kind: 'cloud', id: chat.id, title: chat.title }))}
              </ul>
            )}
          </section>
        ))}
        {standalone.length > 0 && (
          <section className="nav-group">
            <h3 className="nav-project">Unfiled</h3>
            <ul className="nav-list">
              {standalone.map((chat) => chatButton({ kind: 'cloud', id: chat.id, title: chat.title }))}
            </ul>
          </section>
        )}
        {works.length > 0 && (
          <section className="nav-group" aria-label="Live Agentic Works">
            <h3 className="nav-project">Agentic Works</h3>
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
                  },
                  work.origin === 'local' ? 'Local' : 'Hosted',
                ),
              )}
            </ul>
          </section>
        )}
        {secret !== null && (
          <section className="nav-group">
            <h3 className="nav-project">Secret</h3>
            <ul className="nav-list">{chatButton(secret)}</ul>
          </section>
        )}
      </nav>
    </>
  )
}
