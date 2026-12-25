import { STRINGS } from '../../../strings'
import { settled, type ToolCall } from '../timeline/toolCall'
import type { StepRow } from '../timeline/turns'
import {
  askedPath,
  pathsOf,
  queryOf,
  type StepKind,
  shortPath,
  shownCommand,
  stepKind,
} from './callDetails'

export type StepText = { kind: StepKind; verb: string; object: string; code: boolean }

const TEXT = STRINGS.steps

const tenseOf = ({ status }: ToolCall): 'next' | 'now' | 'done' =>
  status === 'waiting' ? 'next' : settled(status) ? 'done' : 'now'

const firstLine = (text: string): string => text.trim().split('\n', 1)[0]

function filesText(call: ToolCall, folder: string | undefined): string {
  const paths = pathsOf(call).map((path) => shortPath(path, folder))
  if (paths.length === 0) return ''
  return paths.length === 1 ? paths[0] : TEXT.moreFiles(paths[0], paths.length - 1)
}

function searchText(call: ToolCall, folder: string | undefined): string {
  const query = queryOf(call)
  if (query === undefined) return ''
  const place = askedPath(call)
  const quoted = TEXT.quoted(firstLine(query))
  return place === undefined ? quoted : TEXT.inPlace(quoted, shortPath(place, folder))
}

function objectOf(call: ToolCall, kind: StepKind, folder: string | undefined): string {
  if (kind === 'run') return firstLine(shownCommand(call))
  if (kind === 'search') return searchText(call, folder)
  if (kind === 'fetch') return queryOf(call) ?? ''
  return kind === 'use' ? '' : filesText(call, folder)
}

export function stepText(call: ToolCall, folder: string | undefined): StepText {
  const kind = stepKind(call)
  const object = objectOf(call, kind, folder)
  const title = firstLine(call.title === '' ? (call.name ?? '') : call.title)
  if (object === '' && title !== '') return { kind, verb: '', object: title, code: false }
  const verbs = TEXT.verbs[kind]
  return {
    kind,
    verb: verbs[tenseOf(call)],
    object,
    code: kind === 'run',
  }
}

export const joinedStepText = ({ verb, object }: StepText): string =>
  verb === '' ? object : `${verb} ${object}`

const countedThings = (calls: readonly ToolCall[], kind: StepKind): number => {
  if (kind === 'run' || kind === 'search' || kind === 'use' || kind === 'fetch') return calls.length
  const paths = new Set(calls.flatMap(pathsOf))
  return Math.max(paths.size, 1)
}

export function stepsSummary(rows: readonly StepRow[]): string {
  const calls = rows.flatMap((row) => (row.kind === 'tool' ? [row.call] : []))
  const byKind = new Map<StepKind, ToolCall[]>()
  for (const call of calls) {
    const kind = stepKind(call)
    byKind.set(kind, [...(byKind.get(kind) ?? []), call])
  }
  return TEXT.list(
    [...byKind].map(([kind, group]) => TEXT.summary[kind](countedThings(group, kind))),
  )
}

export const secondsBetween = (
  startedAt: number | undefined,
  endedAt: number | undefined,
): number =>
  startedAt === undefined || endedAt === undefined ? 0 : Math.round((endedAt - startedAt) / 1000)

export const durationText = (seconds: number): string => (seconds < 1 ? '' : TEXT.duration(seconds))

export function thoughtText(rows: readonly StepRow[]): string {
  const seconds = rows.reduce(
    (total, row) =>
      row.kind === 'thought' ? total + secondsBetween(row.startedAt, row.endedAt) : total,
    0,
  )
  return seconds < 1 ? TEXT.thought : TEXT.thoughtFor(TEXT.duration(seconds))
}
