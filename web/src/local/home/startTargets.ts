import type { ModelChoice } from '../../features/models/modelChoices'
import type { Harness, LocalSettings } from '../api'
import { usualModel } from '../models/harnessModels'

export function usualTarget(
  harnesses: readonly Harness[],
  settings: LocalSettings | null,
): ModelChoice | null {
  const lead = harnesses.find(({ id }) => id === settings?.lead_harness) ?? harnesses[0]
  return lead === undefined ? null : usualModel(lead.id)
}
