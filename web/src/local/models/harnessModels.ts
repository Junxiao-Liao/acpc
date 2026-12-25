import { modelName } from '../../features/models/agentNames'
import { type ModelChoice, type ModelGroup, modelGroup } from '../../features/models/modelChoices'
import { STRINGS } from '../../strings'
import type { Harness } from '../api'

export const usualModel = (
  harness: string,
  name: string = STRINGS.home.defaultModel,
): ModelChoice => ({ harness, id: '', name })

export function modelChoiceOf(
  harnesses: readonly Harness[],
  harness: string,
  model: string | null,
): ModelChoice {
  const id = model?.trim() ?? ''
  if (id === '') return usualModel(harness)
  const known = harnesses.find((item) => item.id === harness)?.models?.find((one) => one.id === id)
  return { harness, id, name: modelName(id, known?.name) }
}

export const modelGroupOf = ({ id, models }: Harness, usualName?: string): ModelGroup => ({
  harness: id,
  items: [usualModel(id, usualName), ...modelGroup(id, models ?? []).items],
})

export const modelGroups = (harnesses: readonly Harness[] | null): ModelGroup[] | null =>
  harnesses === null ? null : harnesses.map((harness) => modelGroupOf(harness))
