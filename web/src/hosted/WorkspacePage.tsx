import type { ThemeChoice } from '../features/appearance/theme'
import { LoadingConversationPage } from '../features/conversation/LoadingConversation'
import { Page } from '../features/frame/Page'
import { PageBoundary } from '../features/frame/PageBoundary'
import { loadAhead } from '../features/navigation/loadAhead'
import { type Route, routeAddress } from '../features/navigation/routes'
import { SessionsPage } from '../features/sessions/SessionsPage'
import type { SessionEntry } from '../features/sessions/sessionEntry'
import { LinkButton } from '../interface/actions/LinkButton'
import { EmptyState } from '../interface/feedback/EmptyState'
import { LoadProblem, type LoadProblemProps } from '../interface/feedback/LoadProblem'
import { STRINGS } from '../strings'
import { NewChat } from './home/NewChat'
import { StartingTemporaryChat } from './home/StartingTemporaryChat'
import { pageProblem } from './shell/pageProblem'
import type { WorkspaceShell } from './shell/useWorkspaceShell'

const Conversation = loadAhead(async () => (await import('./conversation/Conversation')).default)
const HostedSettings = loadAhead(async () => (await import('./HostedSettings')).default)
const ProjectPage = loadAhead(async () => (await import('./projects/ProjectPage')).default)
const ProjectsPage = loadAhead(async () => (await import('./projects/ProjectsPage')).default)

export const PAGES = [Conversation, HostedSettings, ProjectPage, ProjectsPage]

function MissingPage({ title, back, route }: { title: string; back: string; route: Route }) {
  return (
    <Page title="">
      <EmptyState
        title={title}
        action={<LinkButton href={routeAddress(route)}>{back}</LinkButton>}
      />
    </Page>
  )
}

const WaitingPage = ({ problem }: { problem?: LoadProblemProps }) => (
  <Page title="">{problem && <LoadProblem {...problem} />}</Page>
)

const NEW_CHAT = { back: STRINGS.frame.newChat, route: { page: 'new' } } as const

const missingConversation = ({ page }: Route) =>
  page === 'session'
    ? {
        title: STRINGS.sessions.missing,
        back: STRINGS.sessions.allSessions,
        route: { page: 'sessions' } as const,
      }
    : page === 'temporary'
      ? { title: STRINGS.chat.conversation.secretChatClosed, ...NEW_CHAT }
      : { title: STRINGS.chat.conversation.missing, ...NEW_CHAT }

function RoutedConversation({ route, workspace }: { route: Route; workspace: WorkspaceShell }) {
  const { routed, attention } = workspace
  if (routed.state === 'none') return <StartingTemporaryChat />
  if (routed.state === 'missing') return <MissingPage {...missingConversation(route)} />
  if (routed.state !== 'open') return <WaitingPage problem={pageProblem(route, workspace)} />
  const { conversation } = routed
  return (
    <PageBoundary loading={<LoadingConversationPage title={conversation.title} />}>
      <Conversation
        key={`${conversation.kind}-${conversation.id}`}
        selection={conversation}
        onClosed={workspace.conversationClosed}
        onLeave={workspace.leaveConversation}
        onMissing={workspace.missingConversation}
        focusDecisionId={
          attention.attentionFocus?.conversationId === conversation.id
            ? attention.attentionFocus.decisionId
            : null
        }
        onDecisionFocusConsumed={attention.clearAttentionFocus}
      />
    </PageBoundary>
  )
}

function RoutedProject({ id, workspace }: { id: string; workspace: WorkspaceShell }) {
  const { catalog, identity, entries, problems } = workspace
  const project = catalog.projects?.find((item) => item.id === id)
  if (project === undefined)
    return catalog.projects === null ? (
      <WaitingPage problem={problems.projects} />
    ) : (
      <MissingPage
        title={STRINGS.projects.missing}
        back={STRINGS.projects.allProjects}
        route={{ page: 'projects' }}
      />
    )
  const members = new Set(
    catalog.chats?.filter(({ project_id }) => project_id === id).map((chat) => chat.id),
  )
  return (
    <ProjectPage
      key={id}
      identity={identity?.email ?? 'hosted'}
      project={project}
      entries={entries.filter((entry) => members.has(entry.id))}
      more={
        catalog.projectChatMore[id] === true
          ? () => void catalog.loadProjectChats(id, false)
          : undefined
      }
      loadChats={catalog.loadProjectChats}
      onChanged={() => void catalog.reload()}
      onDeleted={() => catalog.forgetProject(id)}
      onCreated={(chat, shown) => {
        if (shown) workspace.openConversation(chat)
        void catalog.reload()
      }}
    />
  )
}

function sessionEntries({ works, entries }: WorkspaceShell): SessionEntry[] | null {
  if (works === null) return null
  return entries.flatMap((entry) => {
    const work = works.find(({ id }) => id === entry.id)
    if (work === undefined) return []
    const onServer = work.origin === 'hosted'
    return [
      {
        ...entry,
        harness: work.harness,
        place: onServer ? STRINGS.sessions.hostedPlace : work.computer,
        runsOn: onServer ? ('server' as const) : ('computer' as const),
      },
    ]
  })
}

export function WorkspacePage({
  route,
  workspace,
  theme,
  onTheme,
}: {
  route: Route
  workspace: WorkspaceShell
  theme: ThemeChoice
  onTheme: (choice: ThemeChoice) => void
}) {
  const { catalog, identity, push } = workspace
  switch (route.page) {
    case 'new':
      return (
        <NewChat
          identity={identity?.email ?? 'hosted'}
          projects={catalog.projects ?? []}
          onCreated={(chat, shown) => {
            if (shown) workspace.openConversation(chat)
            void catalog.reload()
          }}
        />
      )
    case 'projects':
      return (
        <ProjectsPage
          projects={catalog.projects}
          problem={workspace.problems.projects}
          more={catalog.hasMoreProjects ? () => void catalog.loadMoreProjects() : undefined}
          onCreated={() => void catalog.reload()}
        />
      )
    case 'project':
      return <RoutedProject id={route.id} workspace={workspace} />
    case 'sessions':
      return (
        <SessionsPage
          entries={sessionEntries(workspace)}
          problem={workspace.problems.sessions}
          connectCommand={STRINGS.sessions.connectCommand}
          starting={workspace.pending}
          onStart={() => void workspace.startHostedWork()}
          onOpen={(entry) => {
            const item = workspace.attentionItems.find(({ id }) => id === entry.id)
            if (item !== undefined) void workspace.attention.openAttention(item.decision_id)
          }}
        />
      )
    case 'settings':
      return (
        <HostedSettings
          section={route.section}
          email={identity?.email ?? ''}
          theme={theme}
          onTheme={onTheme}
          notifications={{
            available: push.pushAvailable,
            on: push.pushEnabled,
            working: workspace.pending,
            toggle: () => void push.togglePush(),
          }}
          onSignOut={() => void workspace.signOut()}
        />
      )
    default:
      return <RoutedConversation route={route} workspace={workspace} />
  }
}
