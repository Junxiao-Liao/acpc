import { settled, type ToolCall, toolCallAfter } from '../../conversation/timeline/toolCall'
import { type Fields, firstText, identifier, record } from '../../conversation/timeline/values'
import type { SessionEvent } from '../../conversation/types'

const TITLE_LIMIT = 200

const CALL_UPDATES = new Set(['tool_call', 'tool_call_update'])

const letters = (text: string): string => text.replace(/[\s\p{Cc}]/gu, '')

const sameTitle = (full: string, shown: string): boolean =>
  letters(full) === letters(shown) ||
  (shown.length >= TITLE_LIMIT - 1 && letters(full).startsWith(letters(shown)))

const callUpdate = (event: SessionEvent): Fields | null => {
  const update = record(event.update)
  return update !== null && CALL_UPDATES.has(String(update.sessionUpdate)) ? update : null
}

const callKey = (event: SessionEvent, update: Fields): string =>
  `${String(event.session_id ?? '')}\n${String(update.toolCallId)}`

function foldedCall(events: readonly SessionEvent[], key: string): ToolCall | undefined {
  return events.reduce<ToolCall | undefined>((call, event) => {
    const update = callUpdate(event)
    return update === null || callKey(event, update) !== key
      ? call
      : toolCallAfter(key, update, call, undefined)
  }, undefined)
}

function openCallTitled(events: readonly SessionEvent[], title: string): ToolCall | undefined {
  const tried = new Set<string>()
  for (const event of events.toReversed()) {
    const update = callUpdate(event)
    const named = firstText(update?.title)
    if (update === null || named === undefined || !sameTitle(named, title)) continue
    const key = callKey(event, update)
    if (tried.has(key)) continue
    tried.add(key)
    const call = foldedCall(events, key)
    if (call !== undefined && !settled(call.status)) return call
  }
  return undefined
}

function detailsOf(card: Fields): Fields {
  const command = firstText(card.command)
  const input = record(card.arguments)
  const paths = Array.isArray(card.paths) ? card.paths : []
  const path = identifier(paths[0]) ?? identifier(record(paths[0])?.path) ?? ''
  return {
    ...(command === undefined ? {} : { kind: 'execute' }),
    ...(command === undefined && card.arguments === undefined
      ? {}
      : { rawInput: command === undefined ? card.arguments : { ...input, command } }),
    ...(paths.length === 0 ? {} : { locations: paths }),
    ...(card.diff === undefined || card.diff === null
      ? {}
      : { diff: typeof card.diff === 'string' ? { path, patch: card.diff } : card.diff }),
  }
}

export function approvalCall(
  events: readonly SessionEvent[],
  card: Fields,
  title: string,
): ToolCall {
  const details = detailsOf(card)
  const known = openCallTitled(events, title)
  return toolCallAfter(String(card.decision_id), { title, ...details }, known, undefined)
}
