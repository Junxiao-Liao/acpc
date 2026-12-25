import { useState } from 'react'

import { useStoredTheme } from '../features/appearance/useTheme'
import { AppFrame } from '../features/frame/AppFrame'
import { PageBoundary } from '../features/frame/PageBoundary'
import { routeAddress } from '../features/navigation/routes'
import { usePreload } from '../features/navigation/usePreload'
import { useRoute } from '../features/navigation/useRoute'
import { SearchLauncher } from '../features/search/SearchLauncher'
import { searchGroups } from '../features/search/searchItems'
import { STRINGS } from '../strings'
import { HostedSidebar } from './HostedSidebar'
import { useWorkspaceShell } from './shell/useWorkspaceShell'
import { loadConversation, WorkspacePage } from './WorkspacePage'

export function Workspace() {
  const route = useRoute()
  const workspace = useWorkspaceShell(route)
  const { catalog, entries } = workspace
  const [theme, setTheme] = useStoredTheme()
  const [searching, setSearching] = useState(false)
  usePreload(loadConversation)

  return (
    <>
      <AppFrame
        address={routeAddress(route)}
        sidebar={(layout) => (
          <HostedSidebar
            layout={layout}
            route={route}
            workspace={workspace}
            theme={theme}
            onTheme={setTheme}
            onSearch={() => setSearching(true)}
          />
        )}
      >
        <PageBoundary key={route.page}>
          <WorkspacePage route={route} workspace={workspace} theme={theme} onTheme={setTheme} />
        </PageBoundary>
      </AppFrame>
      <SearchLauncher
        open={searching}
        onOpenChange={setSearching}
        label={STRINGS.frame.searchDialog.placeholder}
        groups={() => searchGroups(entries, catalog.projects ?? [], STRINGS.frame.newChat)}
        loadMore={
          catalog.hasMoreChats && !catalog.loadingChats ? () => catalog.loadMoreChats() : undefined
        }
      />
    </>
  )
}
