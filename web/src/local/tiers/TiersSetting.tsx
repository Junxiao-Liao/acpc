import { SaveMark } from '../../features/settings/SaveMark'
import { SettingsActions } from '../../features/settings/SettingsActions'
import { Button } from '../../interface/actions/Button'
import { ErrorNotice } from '../../interface/feedback/ErrorNotice'
import { Skeleton } from '../../interface/feedback/Skeleton'
import { SegmentedControl } from '../../interface/fields/SegmentedControl'
import { STRINGS } from '../../strings'
import type { TierMode } from '../api'
import { NeedsHarness } from '../harnesses/NeedsHarness'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'
import { DelegationGroup } from './DelegationGroup'
import { LimitsGroup } from './LimitsGroup'
import { LeadGroup, TierGroup } from './TierGroup'
import { activeTiers, firstUnlimitedSubscription, withMode } from './tierSetup'
import { useTierSetup } from './useTierSetup'

const TEXT = STRINGS.tiers

const MODES: ReadonlyArray<{ value: TierMode; label: string }> = [
  { value: 'solo', label: TEXT.modes.solo },
  { value: 'two_tier', label: TEXT.modes.two_tier },
  { value: 'three_tier', label: TEXT.modes.three_tier },
]

function TierProblemNotice({ tiers }: { tiers: ReturnType<typeof useTierSetup> }) {
  const { problem } = tiers
  if (problem === null) return null
  return (
    <div className="mb-5">
      {problem.kind === 'conflict' ? (
        <ErrorNotice
          title={TEXT.changedElsewhere}
          actions={
            <>
              <Button size="small" variant="primary" onClick={tiers.keepMine}>
                {TEXT.keepMine}
              </Button>
              <Button size="small" onClick={tiers.takeOther}>
                {TEXT.takeOther}
              </Button>
            </>
          }
        />
      ) : (
        <ErrorNotice
          title={problem.text}
          actions={
            <Button size="small" onClick={tiers.retry}>
              {STRINGS.common.actions.retry}
            </Button>
          }
        />
      )}
    </div>
  )
}

export function TiersSetting({ workspace }: { workspace: LocalWorkspaceState }) {
  const harnesses = workspace.harnesses ?? []
  const tiers = useTierSetup(workspace.api, harnesses, workspace.refresh)
  const { setup, change } = tiers
  if (workspace.harnesses !== null && harnesses.length === 0) return <NeedsHarness />
  return (
    <div className="@container">
      <SettingsActions>
        <SaveMark state={tiers.saveState} />
      </SettingsActions>
      <TierProblemNotice tiers={tiers} />
      {setup === null && tiers.problem === null && <Skeleton className="h-40 rounded-card" />}
      {setup !== null && (
        <>
          <div className="max-w-md">
            <SegmentedControl
              label={TEXT.mode}
              value={setup.tier_mode}
              options={MODES}
              onChange={(mode) => change((current) => withMode(current, mode, harnesses))}
            />
          </div>
          <LeadGroup setup={setup} harnesses={harnesses} onChange={change} />
          {activeTiers(setup.tier_mode).map((tier) => (
            <TierGroup
              key={tier}
              tier={tier}
              setup={setup}
              harnesses={harnesses}
              unlimited={firstUnlimitedSubscription(setup, harnesses)}
              onChange={change}
            />
          ))}
          <LimitsGroup setup={setup} onChange={change} />
          {setup.tier_mode !== 'solo' && <DelegationGroup setup={setup} onChange={change} />}
        </>
      )}
    </div>
  )
}
