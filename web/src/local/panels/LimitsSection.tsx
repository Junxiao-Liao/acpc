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
  const usedHarnesses = activeTiers(setup.tier_mode)
    .flatMap((tier) => candidatesOf(setup, tier))
    .map((candidate) => candidate.harness_id)
  const limitedHarnesses = setup.concurrency_limits.map((limit) => limit.harness_id)
  const harnessIds = [...new Set([...usedHarnesses, ...limitedHarnesses])].sort()
  const isConsumerSubscription = (id: string) =>
    harnesses.some((harness) => harness.id === id && harness.consumer_subscription)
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
      {harnessIds.map((id) => (
        <div key={id} className="tier-limits">
          {limitField(id, null)}
          {isConsumerSubscription(id) &&
            usedHarnesses.includes(id) &&
            limitOf(setup, id, null) === 0 && (
              <p className="tier-note" role="status">
                {STRINGS.settings.tiers.consumerSubscription}
              </p>
            )}
          {limitedModels(setup, id).map((model) => limitField(id, model))}
        </div>
      ))}
    </fieldset>
  )
}
