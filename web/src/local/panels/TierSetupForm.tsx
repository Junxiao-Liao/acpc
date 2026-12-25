import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import { LimitsSection } from './LimitsSection'
import { LeadSection, TierSection } from './TierSection'
import { TopologySelector } from './TopologySelector'
import { activeTiers } from './tierSetup'
import { useTierSetup } from './useTierSetup'

type TierSetupFormProps = {
  harnesses: Harness[]
  onSaved: () => Promise<void>
}

export function TierSetupForm({ harnesses, onSaved }: TierSetupFormProps) {
  const { setup, change, save, saving, status } = useTierSetup(harnesses, onSaved)
  const fields = { harnesses, change }
  return (
    <>
      {setup !== null && (
        <form className="create-form" onSubmit={(event) => void save(event)}>
          <TopologySelector {...fields} setup={setup} />
          <LeadSection {...fields} setup={setup} />
          {activeTiers(setup.tier_mode).map((tier) => (
            <TierSection key={tier} {...fields} tier={tier} setup={setup} />
          ))}
          {setup.tier_mode !== 'solo' && <LimitsSection {...fields} setup={setup} />}
          <button type="submit" disabled={saving}>
            {saving ? STRINGS.settings.tiers.saving : STRINGS.common.actions.save}
          </button>
        </form>
      )}
      {status !== '' && (
        <p role="status" className="muted-block">
          {status}
        </p>
      )}
    </>
  )
}
