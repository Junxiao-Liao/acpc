import { STRINGS } from '../../strings'
import { FusionPanel } from '../FusionPanel'
import { HarnessesPanel } from '../HarnessesPanel'
import type { useLocalWorkspace } from './useLocalWorkspace'

type LocalWorkspaceState = ReturnType<typeof useLocalWorkspace>

function SetupStepper({
  workspace,
  tierBadge,
}: {
  workspace: LocalWorkspaceState
  tierBadge: string
}) {
  const { harnesses, harness, panel } = workspace
  const count = harnesses?.length ?? 0
  return (
    <nav className="setup-stepper" aria-label={STRINGS.works.localWorkspace.setupSteps}>
      <button
        type="button"
        className={panel === 'harnesses' ? undefined : 'quiet-button'}
        onClick={() => workspace.setPanel('harnesses')}
      >
        {STRINGS.works.localWorkspace.harnessesStep(count)}
      </button>
      <button
        type="button"
        className={panel === 'tiers' ? undefined : 'quiet-button'}
        disabled={count === 0}
        onClick={() => workspace.setPanel('tiers')}
      >
        {STRINGS.works.localWorkspace.tiersStep(tierBadge)}
      </button>
      <button
        type="button"
        className={panel === 'models' ? undefined : 'quiet-button'}
        disabled={count === 0}
        onClick={() => workspace.setPanel('models')}
      >
        {STRINGS.works.localWorkspace.modelsStep}
      </button>
      {count > 0 && (
        <button
          type="button"
          disabled={workspace.busy || harness === ''}
          onClick={() => void workspace.create()}
        >
          {STRINGS.works.localWorkspace.startSession}
        </button>
      )}
    </nav>
  )
}

function LoginStatusCard({ workspace }: { workspace: LocalWorkspaceState }) {
  const { harness, loginStatus } = workspace
  if (loginStatus === null) return null
  return (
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
  )
}

function AttentionChooser({ workspace }: { workspace: LocalWorkspaceState }) {
  const { sessions, attention } = workspace
  if (!attention.attentionChooserOpen || attention.attentionItems.length <= 1) return null
  return (
    <section
      className="attention-chooser"
      aria-label={STRINGS.works.localWorkspace.pendingRequests}
    >
      <div className="panel-header-row">
        <strong>{STRINGS.works.localWorkspace.chooseRequest}</strong>
        <button
          type="button"
          className="quiet-button"
          onClick={() => attention.setAttentionChooserOpen(false)}
        >
          {STRINGS.common.actions.close}
        </button>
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
            {STRINGS.works.localWorkspace.attentionChoice(
              session.title ?? session.id.slice(0, 8),
              item.type,
            )}
          </button>
        )
      })}
    </section>
  )
}

export function LocalWorkspaceSetup({
  workspace,
  tierBadge,
}: {
  workspace: LocalWorkspaceState
  tierBadge: string
}) {
  const { harnesses, settings, panel, notice } = workspace
  const showStepper = panel !== 'none' || (harnesses !== null && harnesses.length === 0)
  return (
    <>
      {showStepper && <SetupStepper workspace={workspace} tierBadge={tierBadge} />}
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
      <LoginStatusCard workspace={workspace} />
      {notice !== '' && (
        <p className="catalog-notice" role="status">
          {notice}
        </p>
      )}
      <AttentionChooser workspace={workspace} />
    </>
  )
}
