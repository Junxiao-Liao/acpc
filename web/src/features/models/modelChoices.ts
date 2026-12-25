import type { SessionConfigChoice, SessionModel } from '../../hosted/types'
import { modelName } from './agentNames'

export type ModelChoice = { harness: string; id: string; name: string; typed?: boolean }

export type ModelGroup = { harness: string; items: ModelChoice[] }

export type EffortControl = {
  current?: string
  options: readonly SessionConfigChoice[]
  onChange: (value: string) => void | Promise<void>
}

export type ModelSource =
  | { kind: 'known'; groups: readonly ModelGroup[] | null }
  | {
      kind: 'search'
      harness: string
      search: (query: string) => Promise<{ guidance?: string; matches: SessionModel[] }>
    }

export const modelGroup = (
  harness: string,
  models: readonly { id: string; name?: string }[],
): ModelGroup => ({
  harness,
  items: models.map(({ id, name }) => ({ harness, id, name: modelName(id, name) })),
})

export const sameModel = (
  left: { harness?: string | null; model?: string | null },
  right: ModelChoice,
): boolean =>
  left.model === right.id &&
  (left.harness === undefined || left.harness === null || left.harness === right.harness)
