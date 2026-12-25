import type { SessionConfigChoice, SessionModel } from '../../hosted/types'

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

export function modelGroup(harness: string, models: readonly SessionModel[]): ModelGroup {
  return { harness, items: models.map(({ id, name }) => ({ harness, id, name })) }
}

export const sameModel = (
  left: { harness?: string | null; model?: string | null },
  right: ModelChoice,
): boolean =>
  left.model === right.id &&
  (left.harness === undefined || left.harness === null || left.harness === right.harness)
