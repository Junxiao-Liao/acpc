import { Laptop, Monitor, Play, Search, SquarePen } from 'lucide-react'

import { AccountMenu } from '../features/frame/AccountMenu'
import { Sidebar, type SidebarLayout } from '../features/frame/Sidebar'
import type { Route } from '../features/navigation/routes'
import { SEARCH_SHORTCUT } from '../features/search/SearchLauncher'
import { MenuItem } from '../interface/overlays/Menu'
import { StopIcon } from '../interface/StopIcon'
import { STRINGS } from '../strings'
import type { LocalWorkspaceState } from './workspace/useLocalWorkspace'

export function LocalSidebar({
  layout,
  route,
  workspace,
  onSearch,
}: {
  layout: SidebarLayout
  route: Route
  workspace: LocalWorkspaceState
  onSearch: () => void
}) {
  const { api, entries, groups, activeIds, attention, busy } = workspace
  const toldOnPage = workspace.problem !== undefined && route.page === 'sessions'
  return (
    <Sidebar
      layout={layout}
      onMenu={api?.hasOwnMenu?.() === false ? (x, y) => void api.openMenu?.(x, y) : undefined}
      links={[
        {
          label: STRINGS.frame.newSession,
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
          label: STRINGS.frame.sessions,
          icon: Monitor,
          route: { page: 'sessions' },
          current: route.page === 'sessions',
          waiting: entries.filter(({ state }) => state === 'waiting').length,
        },
      ]}
      groups={toldOnPage ? [] : groups}
      problem={toldOnPage ? undefined : workspace.problem}
      currentId={workspace.selectedId}
      rowMenu={(entry) =>
        activeIds.has(entry.id) ? (
          <MenuItem
            icon={StopIcon}
            disabled={busy}
            onSelect={() => void workspace.release(entry.id)}
          >
            {STRINGS.works.localConversation.stopSession}
          </MenuItem>
        ) : (
          <MenuItem icon={Play} disabled={busy} onSelect={() => void workspace.resume(entry.id)}>
            {STRINGS.works.localConversation.resume}
          </MenuItem>
        )
      }
      onOpenEntry={(entry) => {
        if (entry.state === 'waiting') void attention.openAttention(entry.id)
      }}
      account={
        <AccountMenu
          name={STRINGS.works.localWorkspace.thisComputer}
          mark={Laptop}
          rail={layout.kind === 'rail'}
          theme={workspace.theme}
          onTheme={workspace.setTheme}
          onLeave={layout.kind === 'drawer' ? layout.close : undefined}
        />
      }
    />
  )
}
