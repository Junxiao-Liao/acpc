import { type ReactNode, useCallback, useState } from 'react'
import { LoadingConversationPage } from '../features/conversation/LoadingConversation'
import { AppFrame } from '../features/frame/AppFrame'
import { Page } from '../features/frame/Page'
import { PageBoundary } from '../features/frame/PageBoundary'
import { loadAhead, useLoadAhead } from '../features/navigation/loadAhead'
import { type Route, routeAddress } from '../features/navigation/routes'
import { goTo, useRoute } from '../features/navigation/useRoute'
import { SearchLauncher } from '../features/search/SearchLauncher'
import { searchGroups } from '../features/search/searchItems'
import { SessionsPage } from '../features/sessions/SessionsPage'
import { LinkButton } from '../interface/actions/LinkButton'
import { EmptyState } from '../interface/feedback/EmptyState'
import { LoadProblem } from '../interface/feedback/LoadProblem'
import { STRINGS } from '../strings'
import { hasWorkers } from './api'
import { LocalStart } from './home/LocalStart'
import { LocalSidebar } from './LocalSidebar'
import { type LocalWorkspaceState, useLocalWorkspace } from './workspace/useLocalWorkspace'
import { useWindowCommands } from './workspace/useWindowCommands'

const LocalConversation = loadAhead(async () => (await import('./LocalConversation')).default)
const LocalSettings = loadAhead(async () => (await import('./settings/LocalSettings')).default)
const PAGES = [LocalConversation, LocalSettings]

function OpenSession({ id, workspace }: { id: string; workspace: LocalWorkspaceState }) {
  const { sessions, activeIds, attention, busy, harnesses, settings, api } = workspace
  const session = sessions?.find((item) => item.id === id)
  const active = activeIds.has(id)
  if (session === undefined && !active)
    return sessions === null ? (
      <Page title="">{workspace.problem && <LoadProblem {...workspace.problem} />}</Page>
    ) : (
      <Page title="">
        <EmptyState
          title={STRINGS.sessions.missing}
          action={
            <LinkButton href={routeAddress({ page: 'sessions' })}>
              {STRINGS.sessions.allSessions}
            </LinkButton>
          }
        />
      </Page>
    )
  return (
    <PageBoundary
      loading={
        <LoadingConversationPage title={session?.title ?? STRINGS.works.localWorkspace.untitled} />
      }
    >
      <LocalConversation
        key={id}
        id={id}
        session={session}
        active={active}
        busy={busy}
        canSwarm={hasWorkers(settings) && api?.boards !== undefined}
        harnesses={harnesses ?? []}
        onResume={() => workspace.resume(id)}
        onRelease={() => void workspace.release(id)}
        focusDecisionId={attention.focus?.sessionId === id ? attention.focus.decisionId : null}
        onDecisionFocusConsumed={attention.clearFocus}
      />
    </PageBoundary>
  )
}

function RoutedPage({
  route,
  workspace,
}: {
  route: Route
  workspace: LocalWorkspaceState
}): ReactNode {
  switch (route.page) {
    case 'session':
      return <OpenSession id={route.id} workspace={workspace} />
    case 'sessions':
      return (
        <SessionsPage
          entries={workspace.sessions === null ? null : workspace.entries}
          problem={workspace.problem}
          starting={false}
          onStart={() => goTo({ page: 'new' })}
          onOpen={(entry) => {
            if (entry.state === 'waiting') void workspace.attention.openAttention(entry.id)
          }}
        />
      )
    case 'settings':
      return <LocalSettings section={route.section} workspace={workspace} />
    default:
      return <LocalStart workspace={workspace} />
  }
}

export function LocalWorkspace() {
  const route = useRoute()
  const workspace = useLocalWorkspace(route)
  const [searching, setSearching] = useState(false)
  const watchSidebarCommand = useWindowCommands(
    workspace.api,
    useCallback(() => setSearching(true), []),
  )
  useLoadAhead(PAGES)
  if (workspace.api === undefined)
    return (
      <main className="flex h-dvh items-center justify-center">
        <EmptyState title={STRINGS.works.localWorkspace.unavailable} />
      </main>
    )
  return (
    <>
      <AppFrame
        address={routeAddress(route)}
        watchSidebarCommand={watchSidebarCommand}
        sidebar={(layout) => (
          <LocalSidebar
            layout={layout}
            route={route}
            workspace={workspace}
            onSearch={() => setSearching(true)}
          />
        )}
      >
        <PageBoundary key={route.page}>
          <RoutedPage route={route} workspace={workspace} />
        </PageBoundary>
      </AppFrame>
      <SearchLauncher
        open={searching}
        onOpenChange={setSearching}
        label={STRINGS.sessions.search}
        groups={() => searchGroups(workspace.entries, [], STRINGS.frame.newSession)}
      />
    </>
  )
}
