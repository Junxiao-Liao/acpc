import { Folder, GhostIcon, type LucideIcon, MessageSquare, Monitor, SquarePen } from 'lucide-react'

import { STRINGS } from '../../strings'
import type { ConversationEntry } from '../frame/conversationEntry'
import { type Route, routeAddress } from '../navigation/routes'

export type SearchItem = {
  key: string
  title: string
  detail?: string
  folder?: string
  icon: LucideIcon
  route: Route
}

export type SearchGroup = { label: string; items: SearchItem[] }

const ENTRY_ICONS = { chat: MessageSquare, temporary: GhostIcon, session: Monitor }

const entryItem = (entry: ConversationEntry): SearchItem => ({
  key: routeAddress(entry.route),
  title: entry.title,
  detail: entry.detail,
  folder: entry.folder,
  icon: ENTRY_ICONS[entry.kind],
  route: entry.route,
})

export function searchGroups(
  entries: readonly ConversationEntry[],
  projects: ReadonlyArray<{ id: string; title: string }>,
  newConversation: string,
): SearchGroup[] {
  const of = (sessions: boolean) =>
    entries.filter((entry) => (entry.kind === 'session') === sessions).map(entryItem)
  const groups: SearchGroup[] = [
    {
      label: STRINGS.frame.searchDialog.actions,
      items: [{ key: 'new', title: newConversation, icon: SquarePen, route: { page: 'new' } }],
    },
    { label: STRINGS.frame.searchDialog.chats, items: of(false) },
    { label: STRINGS.frame.sessions, items: of(true) },
    {
      label: STRINGS.frame.projects,
      items: projects.map(({ id, title }) => ({
        key: `project-${id}`,
        title,
        icon: Folder,
        route: { page: 'project', id },
      })),
    },
  ]
  return groups.filter((group) => group.items.length > 0)
}
