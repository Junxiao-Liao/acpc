import type { SessionConfigChoice } from '../../hosted/types'
import type { ConcurrencyLimit, Harness, TierCandidate, TierMode, TierSetup } from '../api'

export type DownstreamTier = 'middle' | 'worker'
export type Composition = Pick<TierCandidate, 'harness_id' | 'model_id' | 'effort'>

const DEFAULT_INTELLIGENCE = 5
const CANDIDATES_OF = { middle: 'middle_candidates', worker: 'worker_candidates' } as const

export const INTELLIGENCE_LEVELS = [10, 9, 8, 7, 6, 5, 4, 3, 2, 1]
export const LIMIT_CHOICES = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 16, 20, 24, 32, 48, 64]

export function activeTiers(mode: TierMode): DownstreamTier[] {
  if (mode === 'solo') return []
  return mode === 'two_tier' ? ['worker'] : ['middle', 'worker']
}

export function candidatesOf(setup: TierSetup, tier: DownstreamTier): TierCandidate[] {
  return setup[CANDIDATES_OF[tier]]
}

function withCandidates(
  setup: TierSetup,
  tier: DownstreamTier,
  candidates: TierCandidate[],
): TierSetup {
  return { ...setup, [CANDIDATES_OF[tier]]: candidates }
}

function sameComposition(left: Composition, right: Composition): boolean {
  return (
    left.harness_id === right.harness_id &&
    (left.model_id ?? '').trim() === (right.model_id ?? '').trim() &&
    (left.effort ?? '') === (right.effort ?? '')
  )
}

function isRepeated(candidates: TierCandidate[], index: number): boolean {
  return candidates.slice(0, index).some((earlier) => sameComposition(earlier, candidates[index]))
}

export function repeatsEarlierCandidate(
  setup: TierSetup,
  tier: DownstreamTier,
  index: number,
): boolean {
  return isRepeated(candidatesOf(setup, tier), index)
}

export function addCandidate(
  setup: TierSetup,
  tier: DownstreamTier,
  harnesses: Harness[],
): TierSetup {
  const candidates = candidatesOf(setup, tier)
  const unused = harnesses.find(
    (harness) => !candidates.some((candidate) => candidate.harness_id === harness.id),
  )
  const harness = unused ?? harnesses[0]
  if (harness === undefined) return setup
  return withCandidates(setup, tier, [
    ...candidates,
    {
      harness_id: harness.id,
      model_id: null,
      effort: null,
      intelligence: DEFAULT_INTELLIGENCE,
      note: null,
    },
  ])
}

export function changeCandidate(
  setup: TierSetup,
  tier: DownstreamTier,
  index: number,
  change: Partial<TierCandidate>,
): TierSetup {
  return withCandidates(
    setup,
    tier,
    candidatesOf(setup, tier).map((candidate, position) =>
      position === index ? { ...candidate, ...change } : candidate,
    ),
  )
}

export function removeCandidate(setup: TierSetup, tier: DownstreamTier, index: number): TierSetup {
  return withCandidates(
    setup,
    tier,
    candidatesOf(setup, tier).filter((_, position) => position !== index),
  )
}

export function withMode(setup: TierSetup, mode: TierMode, harnesses: Harness[]): TierSetup {
  return activeTiers(mode).reduce(
    (next, tier) =>
      candidatesOf(next, tier).length === 0 ? addCandidate(next, tier, harnesses) : next,
    { ...setup, tier_mode: mode, allow_automated_workers: mode !== 'solo' },
  )
}

function isLimitOf(limit: ConcurrencyLimit, harnessId: string, modelId: string | null): boolean {
  return limit.harness_id === harnessId && limit.model_id === modelId
}

export function limitOf(setup: TierSetup, harnessId: string, modelId: string | null): number {
  return (
    setup.concurrency_limits.find((limit) => isLimitOf(limit, harnessId, modelId))
      ?.max_concurrent ?? 0
  )
}

export function withLimit(
  setup: TierSetup,
  harnessId: string,
  modelId: string | null,
  max: number,
): TierSetup {
  const others = setup.concurrency_limits.filter((limit) => !isLimitOf(limit, harnessId, modelId))
  return {
    ...setup,
    concurrency_limits:
      max === 0
        ? others
        : [...others, { harness_id: harnessId, model_id: modelId, max_concurrent: max }],
  }
}

type LimitPlace = Pick<ConcurrencyLimit, 'harness_id' | 'model_id'>

const samePlace = (left: LimitPlace, right: LimitPlace) =>
  left.harness_id === right.harness_id && left.model_id === right.model_id

export function limitsOutsideCandidates(setup: TierSetup): LimitPlace[] {
  const chosen = activeTiers(setup.tier_mode).flatMap((tier) => candidatesOf(setup, tier))
  const modelsOf = (harness: string) =>
    new Set(chosen.filter((one) => one.harness_id === harness).map((one) => one.model_id))
  const shared = [...new Set(chosen.map((one) => one.harness_id))]
    .filter((harness) => modelsOf(harness).size > 1)
    .map((harness) => ({ harness_id: harness, model_id: null }))
  return [...shared, ...setup.concurrency_limits].filter(
    (place, index, places) =>
      !chosen.some((one) => samePlace(one, place)) &&
      places.findIndex((other) => samePlace(other, place)) === index,
  )
}

export function firstUnlimitedSubscription(setup: TierSetup, harnesses: Harness[]) {
  const subscriptions = new Set(
    harnesses.filter((one) => one.consumer_subscription).map(({ id }) => id),
  )
  return activeTiers(setup.tier_mode)
    .flatMap((tier) =>
      candidatesOf(setup, tier).map((candidate, index) => ({ tier, index, candidate })),
    )
    .find(
      ({ candidate: { harness_id, model_id } }) =>
        subscriptions.has(harness_id) &&
        limitOf(setup, harness_id, model_id) === 0 &&
        limitOf(setup, harness_id, null) === 0,
    )
}

export function toSave(setup: TierSetup): TierSetup {
  const distinct = (candidates: TierCandidate[]) =>
    candidates.filter((_, index) => !isRepeated(candidates, index))
  return {
    ...setup,
    middle_candidates: distinct(setup.middle_candidates),
    worker_candidates: distinct(setup.worker_candidates),
  }
}

export function effortOptions(
  harness: Harness | undefined,
  modelId: string | null,
): SessionConfigChoice[] {
  const model = modelId ?? harness?.default_model ?? ''
  const ofModel = harness?.model_effort_options?.[model] ?? []
  const options = ofModel.length > 0 ? ofModel : (harness?.effort_options ?? [])
  return options.filter((option) => option.value.trim() !== '')
}
