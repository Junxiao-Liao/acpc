import { type ModelGroup, modelGroup } from '../../features/models/modelChoices'
import type { TargetsResponse } from '../types'

export const targetGroups = (targets: TargetsResponse | null): ModelGroup[] | null =>
  targets === null
    ? null
    : targets.targets.map(({ harness, models }) =>
        modelGroup(
          harness,
          models.map((id) => ({ id })),
        ),
      )
