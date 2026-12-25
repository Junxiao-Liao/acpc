import { readIncrementally } from '../timeline/readIncrementally'
import { type ToolCall, toolCallAfter } from '../timeline/toolCall'
import { identifier, record } from '../timeline/values'
import type { SessionEvent } from '../types'
import { type FileDiff, fileDiff } from './lineDiff'

export type ChangedFile = {
  path: string
  created: boolean
  added: number
  removed: number
  diffs: readonly FileDiff[]
}

export type SessionChanges = { files: readonly ChangedFile[]; added: number; removed: number }

const sum = (diffs: readonly { added: number; removed: number }[]) => ({
  added: diffs.reduce((total, { added }) => total + added, 0),
  removed: diffs.reduce((total, { removed }) => total + removed, 0),
})

function changesOf(calls: Iterable<ToolCall>): SessionChanges {
  const byPath = new Map<string, FileDiff[]>()
  for (const call of calls) {
    if (call.status !== 'done') continue
    for (const diff of call.changes.map(fileDiff))
      byPath.set(diff.path, [...(byPath.get(diff.path) ?? []), diff])
  }
  const files = [...byPath].map(([path, diffs]) => ({
    path,
    created: diffs[0]?.created === true,
    ...sum(diffs),
    diffs,
  }))
  return { files, ...sum(files) }
}

export const createSessionChanges = () =>
  readIncrementally<SessionChanges>(() => {
    const calls = new Map<string, ToolCall>()
    let binding = 0
    let known: SessionChanges = { files: [], added: 0, removed: 0 }
    let outdated = false
    const apply = (event: SessionEvent) => {
      if (event.kind === 'harness_bound') binding += 1
      const update = record(event.update)
      const kind = update?.sessionUpdate
      if (update === null || (kind !== 'tool_call' && kind !== 'tool_call_update')) return
      const id = identifier(update.toolCallId ?? update.tool_call_id ?? update.id)
      if (id === null) return
      const key = `${String(event.session_id ?? '')}:${String(binding)}:${id}`
      const call = toolCallAfter(key, update, calls.get(key), undefined)
      calls.set(key, call)
      outdated ||= call.changes.length > 0
    }
    return {
      apply,
      result: () => {
        if (outdated) known = changesOf(calls.values())
        outdated = false
        return known
      },
    }
  })
