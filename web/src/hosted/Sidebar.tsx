import type { Chat, Conversation, Project } from './types'

type SidebarProps = {
  projects: Project[]
  chats: Chat[]
  active: Conversation | null
  secret: Conversation | null
  collapsed: boolean
  onSelect: (conversation: Conversation) => void
  onToggle: () => void
}

export function Sidebar({ projects, chats, active, secret, collapsed, onSelect, onToggle }: SidebarProps) {
  const chatButton = (chat: Conversation) => (
    <li key={`${chat.kind}-${chat.id}`}>
      <button
        type="button"
        className="nav-chat"
        aria-current={active !== null && active.id === chat.id && active.kind === chat.kind ? 'true' : undefined}
        onClick={() => onSelect(chat)}
      >
        {chat.title}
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
            <h3 className="nav-project">{project.title}</h3>
            {members.length > 0 && <ul className="nav-list">{members.map((chat) => chatButton({ kind: 'cloud', id: chat.id, title: chat.title }))}</ul>}
          </section>
        ))}
        {standalone.length > 0 && (
          <section className="nav-group">
            <h3 className="nav-project">Unfiled</h3>
            <ul className="nav-list">{standalone.map((chat) => chatButton({ kind: 'cloud', id: chat.id, title: chat.title }))}</ul>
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
