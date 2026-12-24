import { STRINGS } from '../strings'
import { LocalConversation } from './LocalConversation'
import { LocalNewSession } from './LocalNewSession'
import { LocalSidebar } from './workspace/LocalSidebar'
import { LocalWorkspaceSetup } from './workspace/LocalWorkspaceSetup'
import { LocalWorkspaceTopbar } from './workspace/LocalWorkspaceTopbar'
import { useLocalWorkspace } from './workspace/useLocalWorkspace'

export function LocalWorkspace() {
  const workspace = useLocalWorkspace()
  const {
    harnesses,
    settings,
    sessions,
    harness,
    navCollapsed,
    selectedId,
    sessionQuery,
    activeIds,
    busy,
    attention,
  } = workspace

  if (!workspace.apiAvailable) {
    return <p className="empty-state">{STRINGS.works.localWorkspace.unavailable}</p>
  }

  const tierBadge =
    settings?.tier_mode === 'three_tier'
      ? STRINGS.common.tiers.three
      : settings?.tier_mode === 'two_tier'
        ? STRINGS.common.tiers.two
        : STRINGS.common.tiers.solo
  const selectedSession = sessions?.find((item) => item.id === selectedId)
  const openNewChat = () => {
    attention.clearAttentionFocus()
    workspace.setSelectedId(null)
    workspace.setNavCollapsed(true)
  }
  const selectSession = (id: string) => {
    attention.clearAttentionFocus()
    workspace.setSelectedId(id)
    workspace.setNavCollapsed(true)
  }

  return (
    <div className="workspace">
      <button
        type="button"
        className="nav-toggle"
        aria-expanded={!navCollapsed}
        aria-controls="local-sidebar"
        aria-label={STRINGS.common.labels.conversations}
        onClick={() => workspace.setNavCollapsed((current) => !current)}
      >
        <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden="true" focusable="false">
          <path
            d="M4 6h14M4 11h14M4 16h14"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
          />
        </svg>
      </button>
      <LocalWorkspaceTopbar workspace={workspace} tierBadge={tierBadge} />
      <LocalWorkspaceSetup workspace={workspace} tierBadge={tierBadge} />
      <div className="workspace-body">
        <LocalSidebar
          collapsed={navCollapsed}
          harnesses={harnesses}
          harness={harness}
          setHarness={workspace.setHarness}
          busy={busy}
          attentionCount={attention.attentionCount}
          openAttentionList={attention.openAttentionList}
          refresh={workspace.refresh}
          openNewChat={openNewChat}
          sessionQuery={sessionQuery}
          setSessionQuery={workspace.setSessionQuery}
          sessions={sessions}
          activeIds={activeIds}
          selectedId={selectedId}
          selectSession={selectSession}
        />
        <main className="workspace-main">
          {selectedId === null ? (
            (harnesses?.length ?? 0) > 0 ? (
              <LocalNewSession
                key={harness}
                harness={harness}
                busy={busy}
                onStarted={workspace.markSessionActive}
                onRefresh={workspace.refresh}
                onNotice={workspace.setNotice}
              />
            ) : (
              <p className="empty-state">{STRINGS.works.localWorkspace.emptyHarnesses}</p>
            )
          ) : (
            <LocalConversation
              key={selectedId}
              id={selectedId}
              title={selectedSession?.title}
              harnessSlug={selectedSession?.harness}
              active={activeIds.has(selectedId)}
              busy={busy}
              harnesses={harnesses ?? []}
              onResume={() => workspace.resume(selectedId)}
              onRelease={() => void workspace.release(selectedId)}
              focusDecisionId={
                attention.attentionFocus?.sessionId === selectedId
                  ? attention.attentionFocus.decisionId
                  : null
              }
              onDecisionFocusConsumed={attention.clearAttentionFocus}
            />
          )}
        </main>
      </div>
    </div>
  )
}
