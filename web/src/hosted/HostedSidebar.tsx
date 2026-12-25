import { Bell, Folder, Monitor, Search, SquarePen } from 'lucide-react'
import { useState } from 'react'

import type { ThemeChoice } from '../features/appearance/theme'
import { AccountMenu } from '../features/frame/AccountMenu'
import type { ConversationEntry } from '../features/frame/conversationEntry'
import { Sidebar, type SidebarLayout } from '../features/frame/Sidebar'
import type { Route } from '../features/navigation/routes'
import { SEARCH_SHORTCUT } from '../features/search/SearchLauncher'
import { MenuItem } from '../interface/overlays/Menu'
import { STRINGS } from '../strings'
import { LeaveDialog, leaveChoice } from './conversation/ConversationMenu'
import type { WorkspaceShell } from './shell/useWorkspaceShell'
import type { Conversation } from './types'

const KINDS = { chat: 'cloud', temporary: 'secret', session: 'work' } as const

export function HostedSidebar({
  layout,
  route,
  workspace,
  theme,
  onTheme,
  onSearch,
}: {
  layout: SidebarLayout
  route: Route
  workspace: WorkspaceShell
  theme: ThemeChoice
  onTheme: (choice: ThemeChoice) => void
  onSearch: () => void
}) {
  const [leaving, setLeaving] = useState<Pick<
    Conversation,
    'kind' | 'id' | 'origin' | 'title'
  > | null>(null)
  const { attention, attentionItems, catalog, entries, groups, push, works } = workspace
  const email = workspace.identity?.email ?? ''
  const selectionOf = (entry: ConversationEntry) => ({
    kind: KINDS[entry.kind],
    id: entry.id,
    title: entry.title,
    origin: works?.find(({ id }) => id === entry.id)?.origin,
  })
  const { problems } = workspace
  const toldOnPage =
    (route.page === 'sessions' && problems.sessions !== undefined) ||
    ((route.page === 'projects' || route.page === 'project') && problems.projects !== undefined)
  const waitingSessions = entries.filter(
    ({ kind, state }) => kind === 'session' && state === 'waiting',
  ).length
  return (
    <>
      <Sidebar
        layout={layout}
        links={[
          {
            label: STRINGS.frame.newChat,
            icon: SquarePen,
            route: { page: 'new' },
            current: route.page === 'new',
          },
          {
            label: STRINGS.frame.search,
            icon: Search,
            onSelect: onSearch,
            shortcut: SEARCH_SHORTCUT,
          },
          {
            label: STRINGS.frame.projects,
            icon: Folder,
            route: { page: 'projects' },
            current: route.page === 'projects' || route.page === 'project',
          },
          {
            label: STRINGS.frame.sessions,
            icon: Monitor,
            route: { page: 'sessions' },
            current: route.page === 'sessions',
            waiting: waitingSessions,
          },
        ]}
        groups={toldOnPage ? (groups ?? []) : groups}
        problem={toldOnPage ? undefined : (problems.chats ?? problems.sessions)}
        currentId={'id' in route ? route.id : null}
        rowMenu={(entry) => {
          const leave = leaveChoice(selectionOf(entry))
          return (
            <MenuItem
              icon={leave.icon}
              danger={entry.kind !== 'session'}
              onSelect={() => setLeaving(selectionOf(entry))}
            >
              {leave.label}
            </MenuItem>
          )
        }}
        onOpenEntry={(entry) => {
          const item = attentionItems.find(({ id }) => id === entry.id)
          if (item !== undefined) void attention.openAttention(item.decision_id)
        }}
        older={
          catalog.hasMoreChats
            ? { loading: catalog.loadingChats, load: () => void catalog.loadMoreChats() }
            : undefined
        }
        account={
          <AccountMenu
            name={email}
            mark={email.slice(0, 1).toUpperCase()}
            rail={layout.kind === 'rail'}
            theme={theme}
            onTheme={onTheme}
            notifications={
              push.pushAvailable
                ? { icon: Bell, on: push.pushEnabled, toggle: () => void push.togglePush() }
                : undefined
            }
            onSignOut={() => void workspace.signOut()}
            onLeave={layout.kind === 'drawer' ? layout.close : undefined}
          />
        }
      />
      {leaving !== null && (
        <LeaveDialog
          selection={leaving}
          onConfirm={() => workspace.leaveConversation(leaving)}
          onClose={() => setLeaving(null)}
        />
      )}
    </>
  )
}
