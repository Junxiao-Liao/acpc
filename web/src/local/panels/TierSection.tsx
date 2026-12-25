import { STRINGS } from '../../strings'
import type { Harness, TierSetup } from '../api'
import { CompositionFields } from './CompositionFields'
import type { DownstreamTier } from './tierSetup'
import {
  addCandidate,
  candidatesOf,
  changeCandidate,
  INTELLIGENCE_LEVELS,
  removeCandidate,
  repeatsEarlierCandidate,
} from './tierSetup'

type TierSectionProps = {
  tier: DownstreamTier
  harnesses: Harness[]
  setup: TierSetup
  change: (update: (current: TierSetup) => TierSetup) => void
}

export function LeadSection({ harnesses, setup, change }: Omit<TierSectionProps, 'tier'>) {
  const lead = {
    harness_id: setup.lead_harness ?? '',
    model_id: setup.lead_model,
    effort: setup.lead_effort,
  }
  return (
    <fieldset className="tier-section">
      <legend>{STRINGS.settings.tiers.lead}</legend>
      <div className="tier-candidate">
        <CompositionFields
          name={STRINGS.settings.tiers.lead}
          harnesses={harnesses}
          value={lead}
          onChange={(update) => {
            const next = { ...lead, ...update }
            change((current) => ({
              ...current,
              lead_harness: next.harness_id,
              lead_model: next.model_id,
              lead_effort: next.effort,
            }))
          }}
        />
      </div>
    </fieldset>
  )
}

export function TierSection({ tier, harnesses, setup, change }: TierSectionProps) {
  const candidates = candidatesOf(setup, tier)
  const numbered = candidates.map((candidate, index) => ({ candidate, index }))
  const several = candidates.length > 1
  const label = STRINGS.settings.tiers[tier]
  return (
    <fieldset className="tier-section">
      <legend>{label}</legend>
      {numbered.map(({ candidate, index }) => {
        const name = several ? `${label} ${index + 1}` : label
        return (
          <div key={index} className="tier-candidate">
            <CompositionFields
              name={name}
              harnesses={harnesses}
              value={candidate}
              onChange={(update) =>
                change((current) => changeCandidate(current, tier, index, update))
              }
            />
            {several && (
              <>
                <select
                  className="tier-intelligence"
                  aria-label={STRINGS.settings.tiers.intelligenceOf(name)}
                  value={candidate.intelligence}
                  onChange={(event) => {
                    const intelligence = Number(event.currentTarget.value)
                    change((current) => changeCandidate(current, tier, index, { intelligence }))
                  }}
                >
                  {INTELLIGENCE_LEVELS.map((level) => (
                    <option key={level} value={level}>
                      {STRINGS.settings.tiers.intelligence(level)}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="quiet-button"
                  aria-label={STRINGS.settings.tiers.remove(name)}
                  onClick={() => change((current) => removeCandidate(current, tier, index))}
                >
                  ✕
                </button>
              </>
            )}
            {repeatsEarlierCandidate(setup, tier, index) && (
              <p className="tier-note" role="status">
                {STRINGS.settings.tiers.repeated}
              </p>
            )}
          </div>
        )
      })}
      <button
        type="button"
        className="quiet-button tier-add"
        onClick={() => change((current) => addCandidate(current, tier, harnesses))}
      >
        {STRINGS.settings.tiers.add(label)}
      </button>
    </fieldset>
  )
}
