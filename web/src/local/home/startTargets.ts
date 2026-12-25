import type { ModelChoice, ModelGroup } from '../../features/models/modelChoices'
import { STRINGS } from '../../strings'
import type { Harness, LocalSettings } from '../api'

export const usualModel = (harness: string): ModelChoice => ({
  harness,
  id: '',
  name: STRINGS.home.defaultModel,
})

export function harnessGroups(harnesses: readonly Harness[] | null): ModelGroup[] | null {
  if (harnesses === null) return null
  return harnesses.map(({ id, models }) => ({
    harness: id,
    items: [
      usualModel(id),
      ...(models ?? []).map((model) => ({ harness: id, id: model.id, name: model.name })),
    ],
  }))
}

export function usualTarget(
  harnesses: readonly Harness[],
  settings: LocalSettings | null,
): ModelChoice | null {
  const lead = harnesses.find(({ id }) => id === settings?.lead_harness) ?? harnesses[0]
  return lead === undefined ? null : usualModel(lead.id)
}
