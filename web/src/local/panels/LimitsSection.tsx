import { STRINGS } from '../../strings'
import type { Harness, TierSetup } from '../api'
import {
  activeTiers,
  candidatesOf,
  LIMIT_CHOICES,
  limitedModels,
  limitOf,
  withLimit,
} from './tierSetup'

type LimitsSectionProps = {
  harnesses: Harness[]
  setup: TierSetup
  change: (update: (current: TierSetup) => TierSetup) => void
}

export function LimitsSection({ harnesses, setup, change }: LimitsSectionProps) {
  const usedHarnesses = new Set(
    activeTiers(setup.tier_mode)
      .flatMap((tier) => candidatesOf(setup, tier))
      .map((candidate) => candidate.harness_id),
  )
  const limitField = (harnessId: string, modelId: string | null) => {
    const name = modelId === null ? harnessId : `${harnessId}/${modelId}`
    const max = limitOf(setup, harnessId, modelId)
    return (
      <label key={name} className="tier-limit">
        <span>{name}</span>
        <select
          value={max}
          onChange={(event) => {
            const next = Number(event.currentTarget.value)
            change((current) => withLimit(current, harnessId, modelId, next))
          }}
        >
          <option value={0}>{STRINGS.settings.tiers.noLimit}</option>
          {[...new Set([...LIMIT_CHOICES, ...(max > 0 ? [max] : [])])]
            .sort((left, right) => left - right)
            .map((choice) => (
              <option key={choice} value={choice}>
                {STRINGS.settings.tiers.atOnce(choice)}
              </option>
            ))}
        </select>
      </label>
    )
  }
  return (
    <fieldset className="tier-section">
      <legend>{STRINGS.settings.tiers.limits}</legend>
      {harnesses
        .filter(
          (harness) =>
            usedHarnesses.has(harness.id) ||
            setup.concurrency_limits.some((limit) => limit.harness_id === harness.id),
        )
        .map((harness) => (
          <div key={harness.id} className="tier-limits">
            {limitField(harness.id, null)}
            {harness.consumer_subscription &&
              usedHarnesses.has(harness.id) &&
              limitOf(setup, harness.id, null) === 0 && (
                <p className="tier-note" role="status">
                  {STRINGS.settings.tiers.consumerSubscription}
                </p>
              )}
            {limitedModels(setup, harness.id).map((model) => limitField(harness.id, model))}
          </div>
        ))}
    </fieldset>
  )
}
