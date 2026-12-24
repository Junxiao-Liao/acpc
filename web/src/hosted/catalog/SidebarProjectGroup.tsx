import type { ReactNode } from 'react'
import { STRINGS } from '../../strings'
import type { Chat, Conversation, Project } from '../types'

type SidebarProjectGroupProps = {
  project: Project
  members: Chat[]
  expanded: boolean
  hasMore: boolean
  chatButton: (chat: Conversation, badge?: string) => ReactNode
  onInspectProject: (project: Project) => void
  onLoadProjectChats: (projectId: string, reset?: boolean) => void
  onToggleProject: (projectId: string) => void
  closeOnPhone: () => void
}

export function SidebarProjectGroup({
  project,
  members,
  expanded,
  hasMore,
  chatButton,
  onInspectProject,
  onLoadProjectChats,
  onToggleProject,
  closeOnPhone,
}: SidebarProjectGroupProps) {
  return (
    <section className="nav-group">
      <div className="nav-project-row">
        <button
          type="button"
          className="nav-project-edit"
          aria-expanded={expanded}
          onClick={() => onToggleProject(project.id)}
        >
          {expanded ? STRINGS.works.sidebar.hide : STRINGS.works.sidebar.chats}
        </button>
        <h3 className="nav-project">{project.title}</h3>
        <button
          type="button"
          className="nav-project-edit"
          aria-label={STRINGS.works.sidebar.projectSettings(project.title)}
          onClick={() => {
            onInspectProject(project)
            closeOnPhone()
          }}
        >
          {STRINGS.works.sidebar.notes}
        </button>
      </div>
      {expanded && members.length > 0 && (
        <ul className="nav-list">
          {members.map((chat) => chatButton({ kind: 'cloud', id: chat.id, title: chat.title }))}
        </ul>
      )}
      {expanded && hasMore && (
        <button
          type="button"
          className="quiet-button"
          onClick={() => onLoadProjectChats(project.id)}
        >
          {STRINGS.works.sidebar.loadProjectChats}
        </button>
      )}
    </section>
  )
}
