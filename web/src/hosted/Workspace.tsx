import { STRINGS } from '../strings'
import { NewChatComposer } from './catalog/NewChatComposer'
import { ProjectInspector } from './catalog/ProjectInspector'
import { Sidebar } from './catalog/Sidebar'
import { Conversation } from './conversation/Conversation'
import { useWorkspaceShell } from './useWorkspaceShell'
import { WorkspaceHeader } from './WorkspaceHeader'

export function Workspace() {
  const workspace = useWorkspaceShell()
  const {
    active,
    identity,
    select,
    catalog,
    attentionApi,
    works,
    panel,
    inspectingProject,
    secret,
    collapsed,
    signingOut,
    pending,
    pushAvailable,
    pushEnabled,
    attention,
  } = workspace
  const {
    projects,
    chats,
    catalogNotice,
    reload,
    staleOlder,
    hasMoreProjects,
    hasMoreChats,
    projectChatMore,
    loadMoreProjects,
    loadMoreChats,
    loadProjectChats,
  } = catalog

  const moreActions = (
    <details className="more-actions">
      <summary>{STRINGS.works.hostedWorkspace.moreActions}</summary>
      <button
        type="button"
        className="quiet-button"
        disabled={pending}
        onClick={() => workspace.setPanel(panel === 'project' ? null : 'project')}
      >
        {STRINGS.works.hostedWorkspace.newProject}
      </button>
      <button
        type="button"
        className="quiet-button"
        disabled={pending}
        onClick={() => void workspace.startHostedWork()}
      >
        {STRINGS.works.hostedWorkspace.newHostedWork}
      </button>
      <button
        type="button"
        className="quiet-button"
        disabled={pending || secret !== null}
        onClick={() => void workspace.startSecret()}
      >
        {STRINGS.works.hostedWorkspace.newSecretChat}
      </button>
      {pushAvailable && (
        <button
          type="button"
          className="quiet-button"
          disabled={pending}
          onClick={() => void workspace.togglePush()}
        >
          {pushEnabled
            ? STRINGS.works.hostedWorkspace.disableAlerts
            : STRINGS.works.hostedWorkspace.enableAlerts}
        </button>
      )}
      <button type="button" className="quiet-button" onClick={() => void reload()}>
        {STRINGS.works.hostedWorkspace.refreshCatalog}
      </button>
    </details>
  )

  return (
    <div className="workspace">
      <WorkspaceHeader
        projectPanelOpen={panel === 'project'}
        projectHarness={workspace.projectHarness}
        projectModel={workspace.projectModel}
        setProjectHarness={workspace.setProjectHarness}
        setProjectModel={workspace.setProjectModel}
        pending={pending}
        submitProject={workspace.submitProject}
        catalogNotice={catalogNotice}
        attentionChooserOpen={attention.attentionChooserOpen}
        setAttentionChooserOpen={attention.setAttentionChooserOpen}
        attentionItems={attentionApi.items}
        attentionLabel={attention.attentionLabel}
        openAttention={attention.openAttention}
      />
      <div className="workspace-body">
        <Sidebar
          projects={projects ?? []}
          chats={chats ?? []}
          projectChatMore={projectChatMore}
          hasMoreProjects={hasMoreProjects}
          hasMoreChats={hasMoreChats}
          staleOlder={staleOlder}
          onLoadMoreProjects={() => void loadMoreProjects()}
          onLoadMoreChats={() => void loadMoreChats()}
          works={works}
          active={active}
          secret={secret}
          collapsed={collapsed}
          onToggle={() => workspace.setCollapsed(!collapsed)}
          onSelect={(conversation) => select(conversation)}
          onInspectProject={(project) => workspace.setInspectingProject(project)}
          onLoadProjectChats={(projectId, reset) => void loadProjectChats(projectId, reset)}
          onNewChat={() => select(null)}
          onSignOut={() => void workspace.signOut()}
          signingOut={signingOut}
          attentionCount={attentionApi.items.length}
          onOpenAttention={() => void attention.openAttentionList()}
          actions={moreActions}
        />
        <main className="workspace-main">
          {active === null ? (
            <NewChatComposer
              identity={identity?.email ?? 'hosted'}
              projects={projects ?? []}
              onCreated={(chat) => {
                select(chat)
                void reload()
              }}
            />
          ) : (
            <Conversation
              key={`${active.kind}-${active.id}`}
              selection={active}
              onClosed={workspace.conversationClosed}
              attentionCount={attentionApi.items.length}
              focusDecisionId={
                attention.attentionFocus?.conversationId === active.id
                  ? attention.attentionFocus.decisionId
                  : null
              }
              onDecisionFocusConsumed={attention.clearAttentionFocus}
            />
          )}
        </main>
        {inspectingProject !== null && (
          <ProjectInspector
            project={inspectingProject}
            onUpdated={reload}
            onClose={() => workspace.setInspectingProject(null)}
          />
        )}
      </div>
    </div>
  )
}
