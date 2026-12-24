import { ThemeToggle } from '../../features/appearance/ThemeToggle'
import { storedTheme, themeChoice } from '../../features/appearance/theme'
import { MoreMenu } from '../../features/conversation/ReadingPane'
import { STRINGS } from '../../strings'
import type { useLocalWorkspace } from './useLocalWorkspace'

type LocalWorkspaceState = ReturnType<typeof useLocalWorkspace>

export function LocalWorkspaceTopbar({
  workspace,
  tierBadge,
}: {
  workspace: LocalWorkspaceState
  tierBadge: string
}) {
  const { settings, savingTheme, harness, panel, busyLabel, attention } = workspace
  return (
    <header className="topbar">
      <div className="topbar-brand">
        <span className="brand-mark">{STRINGS.common.brand}</span>
        <span>{STRINGS.works.localWorkspace.local}</span>
        <span className="work-chip">{tierBadge}</span>
        {busyLabel && <span className="muted-inline">{busyLabel}</span>}
      </div>
      <div className="topbar-actions">
        <ThemeToggle
          controlledChoice={settings === null ? storedTheme() : themeChoice(settings.theme)}
          onControlledChoice={workspace.chooseTheme}
          disabled={settings === null || savingTheme}
        />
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
            onClick={() =>
              workspace.setPanel((current) => (current === 'harnesses' ? 'none' : 'harnesses'))
            }
          >
            {STRINGS.works.localWorkspace.harnesses}
          </button>
          <button
            type="button"
            className={panel === 'tiers' ? undefined : 'quiet-button'}
            onClick={() =>
              workspace.setPanel((current) => (current === 'tiers' ? 'none' : 'tiers'))
            }
          >
            {STRINGS.works.localWorkspace.tiers}
          </button>
          <button
            type="button"
            className={panel === 'models' ? undefined : 'quiet-button'}
            onClick={() =>
              workspace.setPanel((current) => (current === 'models' ? 'none' : 'models'))
            }
          >
            {STRINGS.works.localWorkspace.models}
          </button>
          <button
            type="button"
            className="quiet-button"
            disabled={workspace.busy || harness === ''}
            onClick={() => void workspace.startLogin()}
          >
            {STRINGS.works.localWorkspace.harnessLogin}
          </button>
        </MoreMenu>
      </div>
    </header>
  )
}
