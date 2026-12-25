import { type Fields, firstText, record } from '../timeline/values'

export type FileChange =
  | { path: string; before: string | null; after: string; line?: number }
  | { path: string; patch: string }

const patchText = (value: unknown): string | undefined =>
  firstText(value, record(value)?.text, record(value)?.diff)

const pathsInside = (value: unknown): string[] => {
  if (Array.isArray(value)) return value.flatMap(pathsInside)
  const path = record(value)?.path
  return typeof path === 'string' ? [path] : []
}

function changeOf(fields: Fields): FileChange | null {
  const before = fields.oldText ?? fields.old_text
  const after = fields.newText ?? fields.new_text
  const path = firstText(fields.path, ...pathsInside(fields.changes)) ?? ''
  if (path !== '' && (typeof before === 'string' || typeof after === 'string'))
    return {
      path,
      before: typeof before === 'string' ? before : null,
      after: typeof after === 'string' ? after : '',
      ...(typeof fields.line === 'number' ? { line: fields.line } : {}),
    }
  const patch = patchText(
    fields.patch ?? fields.unified_diff ?? fields.unifiedDiff ?? firstText(fields.diff),
  )
  return patch === undefined ? null : { path, patch }
}

export function fileChanges(value: unknown): FileChange[] {
  if (Array.isArray(value)) return value.flatMap(fileChanges)
  const fields = record(value)
  if (fields === null) return []
  const change = changeOf(fields)
  if (change !== null) return [change]
  return Object.values(fields)
    .filter((nested) => typeof nested === 'object')
    .flatMap(fileChanges)
}

export const changeKey = (change: FileChange): string => JSON.stringify(change)

export function distinctChanges(changes: readonly FileChange[]): FileChange[] {
  return [...new Map(changes.map((change) => [changeKey(change), change])).values()]
}
