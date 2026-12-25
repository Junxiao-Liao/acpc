import type { ModelGroup } from '../../features/models/modelChoices'
import type { TargetsResponse } from '../types'

export function targetGroups(targets: TargetsResponse | null): ModelGroup[] | null {
  if (targets === null) return null
  return targets.targets.map(({ harness, models }) => ({
    harness,
    items: models.map((model) => ({ harness, id: model, name: model })),
  }))
}
