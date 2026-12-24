import { MoreMenu } from '../features/conversation/ReadingPane'
import { ThemeToggle } from '../features/appearance/ThemeToggle'
import { storedTheme, themeChoice } from '../features/appearance/theme'
import { FusionPanel } from './FusionPanel'
import { HarnessesPanel } from './HarnessesPanel'
import { LocalConversation } from './LocalConversation'
import { LocalNewSession } from './LocalNewSession'
import { LocalSidebar } from './workspace/LocalSidebar'
import { useLocalWorkspace } from './workspace/useLocalWorkspace'
import { STRINGS } from '../strings'

export function LocalWorkspace() {
  const workspace = useLocalWorkspace()
  const {
    harnesses,
    settings,
    savingTheme,
    sessions,
    harness,
    panel,
    navCollapsed,
    notice,
    loginStatus,
    selectedId,
    sessionQuery,
    activeIds,
    busy,
    busyLabel,
    attention,
  } = workspace

  if (!workspace.apiAvailable) {
    return <p className="empty-state">{STRINGS.works.localWorkspace.unavailable}</p>
  }

  const tierBadge = settings?.tier_mode === 'three_tier'
    ? STRINGS.common.tiers.three
    : settings?.tier_mode === 'two_tier'
      ? STRINGS.common.tiers.two
      : STRINGS.common.tiers.solo
  const showStepper = panel !== 'none' || (harnesses !== null && harnesses.length === 0)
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
          <path d="M4 6h14M4 11h14M4 16h14" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
        </svg>
      </button>
      <header className="topbar">
        <div className="topbar-brand">
          <span className="brand-mark">{STRINGS.common.brand}</span>
          <span>{STRINGS.works.localWorkspace.local}</span>
          <span className="work-chip">{tierBadge}</span>
          {busyLabel && <span className="muted-inline">{busyLabel}</span>}
        </div>
        <div className="topbar-actions">
          <ThemeToggle controlledChoice={settings === null ? storedTheme() : themeChoice(settings.theme)} onControlledChoice={workspace.chooseTheme} disabled={settings === null || savingTheme} />
          <button
            type="button"
            className="quiet-button"
            disabled={attention.attentionCount === 0}
            onClick={() => void attention.openAttentionList()}
          >
            {STRINGS.works.localWorkspace.needsAttentionCount(attention.attentionCount)}
          </button>
          <MoreMenu label={STRINGS.works.localWorkspace.advancedSetup}>
            <button
              type="button"
              className={panel === 'harnesses' ? undefined : 'quiet-button'}
              onClick={() => workspace.setPanel((current) => (current === 'harnesses' ? 'none' : 'harnesses'))}
            >
              {STRINGS.works.localWorkspace.harnesses}
            </button>
            <button
              type="button"
              className={panel === 'tiers' ? undefined : 'quiet-button'}
              onClick={() => workspace.setPanel((current) => (current === 'tiers' ? 'none' : 'tiers'))}
            >
              {STRINGS.works.localWorkspace.tiers}
            </button>
            <button
              type="button"
              className={panel === 'models' ? undefined : 'quiet-button'}
              onClick={() => workspace.setPanel((current) => (current === 'models' ? 'none' : 'models'))}
            >
              {STRINGS.works.localWorkspace.models}
            </button>
            <button
              type="button"
              className="quiet-button"
              disabled={busy || harness === ''}
              onClick={() => void workspace.startLogin()}
            >
              {STRINGS.works.localWorkspace.harnessLogin}
            </button>
          </MoreMenu>
        </div>
      </header>
      {showStepper && (
        <nav className="setup-stepper" aria-label={STRINGS.works.localWorkspace.setupSteps}>
          <button
            type="button"
            className={panel === 'harnesses' ? undefined : 'quiet-button'}
            onClick={() => workspace.setPanel('harnesses')}
          >
            {STRINGS.works.localWorkspace.harnessesStep(harnesses?.length ?? 0)}
          </button>
          <button
            type="button"
            className={panel === 'tiers' ? undefined : 'quiet-button'}
            disabled={(harnesses?.length ?? 0) === 0}
            onClick={() => workspace.setPanel('tiers')}
          >
            {STRINGS.works.localWorkspace.tiersStep(tierBadge)}
          </button>
          <button
            type="button"
            className={panel === 'models' ? undefined : 'quiet-button'}
            disabled={(harnesses?.length ?? 0) === 0}
            onClick={() => workspace.setPanel('models')}
          >
            {STRINGS.works.localWorkspace.modelsStep}
          </button>
          {(harnesses?.length ?? 0) > 0 && (
            <button type="button" disabled={busy || harness === ''} onClick={() => void workspace.create()}>
              {STRINGS.works.localWorkspace.startSession}
            </button>
          )}
        </nav>
      )}
      {panel === 'harnesses' && (
        <HarnessesPanel
          harnesses={harnesses ?? []}
          onChanged={workspace.refresh}
          onClose={() => workspace.setPanel('none')}
          onNextStep={() => workspace.setPanel('tiers')}
          onStartSession={() => void workspace.create()}
        />
      )}
      {(panel === 'tiers' || panel === 'models') && settings !== null && (
        <FusionPanel
          harnesses={harnesses ?? []}
          settings={settings}
          initialTab={panel}
          onSaved={workspace.refresh}
          onClose={() => workspace.setPanel('none')}
          onStartSession={() => void workspace.create()}
        />
      )}
      {loginStatus !== null && (
        <section className="create-panel" aria-label={STRINGS.works.localWorkspace.loginStatus}>
          <div className="panel-header-row">
            <strong>{STRINGS.works.localWorkspace.loginTitle(harness)}</strong>
            <button
              type="button"
              className="quiet-button"
              onClick={() => {
                workspace.stopLoginPoll()
                workspace.setLoginStatus(null)
              }}
            >
              {STRINGS.common.actions.close}
            </button>
          </div>
          {loginStatus.state === 'pending' && <p>{STRINGS.works.localWorkspace.startingLoginFlow}</p>}
          {loginStatus.state === 'awaiting_user' && (
            <div>
              {loginStatus.url && (
                <p>
                  {STRINGS.works.localWorkspace.url} <code>{loginStatus.url}</code>
                </p>
              )}
              {loginStatus.code && (
                <p>
                  {STRINGS.works.localWorkspace.code} <strong>{loginStatus.code}</strong>
                </p>
              )}
              <p className="muted-block">{loginStatus.message}</p>
            </div>
          )}
          {(loginStatus.state === 'succeeded' || loginStatus.state === 'failed') && (
            <p>{loginStatus.message}</p>
          )}
        </section>
      )}
      {notice !== '' && (
        <p className="catalog-notice" role="status">
          {notice}
        </p>
      )}
      {attention.attentionChooserOpen && attention.attentionItems.length > 1 && (
        <section className="attention-chooser" aria-label={STRINGS.works.localWorkspace.pendingRequests}>
          <div className="panel-header-row">
            <strong>{STRINGS.works.localWorkspace.chooseRequest}</strong>
            <button type="button" className="quiet-button" onClick={() => attention.setAttentionChooserOpen(false)}>{STRINGS.common.actions.close}</button>
          </div>
          {attention.attentionItems.map((item) => {
            const session = sessions?.find((entry) => entry.id === item.id)
            if (session === undefined || typeof item.decision_id !== 'string') return null
            return (
              <button
                type="button"
                key={item.decision_id}
                className="attention-choice"
                onClick={() => void attention.openAttention(item.decision_id)}
              >
                {STRINGS.works.localWorkspace.attentionChoice(session.title ?? session.id.slice(0, 8), item.type)}
              </button>
            )
          })}
        </section>
      )}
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
              <p className="empty-state">
                {STRINGS.works.localWorkspace.emptyHarnesses}
              </p>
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
              focusDecisionId={attention.attentionFocus?.sessionId === selectedId ? attention.attentionFocus.decisionId : null}
              onDecisionFocusConsumed={attention.clearAttentionFocus}
            />
          )}
        </main>
      </div>
    </div>
  )
}
