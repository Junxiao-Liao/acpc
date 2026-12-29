import { distinctChanges, type FileChange, fileChanges } from '../changes/fileChanges'
import { plainFields } from './readableFields'
import { imagesAfter, imagesWith, type ToolImage } from './toolImages'
import { type Fields, firstNumber, firstText, record, textInside } from './values'

type ToolStatus = 'waiting' | 'running' | 'done' | 'failed' | 'stopped'

type ToolLocation = { path: string; line?: number }

export type ToolCall = {
  id: string
  title: string
  name?: string
  kind?: string
  status: ToolStatus
  input?: unknown
  locations: readonly ToolLocation[]
  changes: readonly FileChange[]
  images: readonly ToolImage[]
  output: string
  outputCut: boolean
  exitCode?: number
  terminals: readonly string[]
  terminalCommand?: string
  startedAt?: number
  endedAt?: number
}

const OUTPUT_KEPT = 4 * 1024 * 1024

const STATUS: Record<string, ToolStatus> = {
  pending: 'waiting',
  in_progress: 'running',
  paused: 'running',
  completed: 'done',
  done: 'done',
  ok: 'done',
  failed: 'failed',
  error: 'failed',
  cancelled: 'stopped',
}

export const toolStatus = (value: unknown): ToolStatus =>
  typeof value === 'string' ? (STATUS[value] ?? 'running') : 'waiting'

export const settled = (status: ToolStatus): boolean => status !== 'waiting' && status !== 'running'

export const callFailed = (call: ToolCall): boolean =>
  call.status === 'failed' || (call.exitCode ?? 0) !== 0

export function keepEnd(text: string): { output: string; outputCut: boolean } {
  if (text.length <= 2 * OUTPUT_KEPT) return { output: text, outputCut: false }
  const from = text.indexOf('\n', text.length - OUTPUT_KEPT) + 1
  return { output: text.slice(from === 0 ? -OUTPUT_KEPT : from), outputCut: true }
}

function locationsIn(value: unknown): ToolLocation[] {
  if (typeof value === 'string') return [{ path: value }]
  if (Array.isArray(value)) return value.flatMap(locationsIn)
  const fields = record(value)
  const path = firstText(fields?.path, fields?.file, fields?.uri)
  if (path === undefined) return []
  const line = firstNumber(fields?.line, fields?.lineNumber)
  return [{ path, ...(line === undefined ? {} : { line }) }]
}

function terminalsIn(value: unknown): string[] {
  if (Array.isArray(value)) return value.flatMap(terminalsIn)
  const fields = record(value)
  const id = firstText(fields?.terminalId, fields?.terminal_id)
  return fields?.type === 'terminal' && id !== undefined ? [id] : []
}

function exitCodeOf(update: Fields): number | undefined {
  const output = record(update.rawOutput)
  return firstNumber(
    output?.exitCode,
    output?.exit_code,
    record(output?.exitStatus)?.exitCode,
    update.exitCode,
    update.exit_code,
  )
}

const FENCED = /^\s*(`{3,})[^\n]*\n([\s\S]*?)\n?\1\s*$/

const contentText = (content: unknown): string | null => {
  const shown = Array.isArray(content)
    ? content.filter((item) => record(item)?.type !== 'diff')
    : content
  const text = textInside(shown)
  return text === null ? null : (FENCED.exec(text)?.[2] ?? text)
}

const FREE_FORM_KINDS = new Set([undefined, 'other', 'use'])

const freeFormOutput = (update: Fields, kind: string | undefined): string | null =>
  FREE_FORM_KINDS.has(kind) && exitCodeOf(update) === undefined
    ? plainFields(update.rawOutput)
    : null

const outputOf = (update: Fields, kind: string | undefined): string | null =>
  [textInside(update.rawOutput), contentText(update.content), freeFormOutput(update, kind)].find(
    (text) => text !== null && text !== '',
  ) ?? null

const lineOf = (locations: readonly ToolLocation[], path: string): number | undefined => {
  const lines = locations.filter((location) => location.path === path && location.line)
  return lines.length === 1 ? lines[0].line : undefined
}

function withKnownLines(
  changes: readonly FileChange[],
  locations: readonly ToolLocation[],
): FileChange[] {
  return changes.map((change) => {
    if ('patch' in change || change.line !== undefined) return change
    const line = lineOf(locations, change.path)
    return line === undefined ? change : { ...change, line }
  })
}

const EMPTY: Omit<ToolCall, 'id'> = {
  title: '',
  status: 'waiting',
  locations: [],
  changes: [],
  images: [],
  output: '',
  outputCut: false,
  terminals: [],
}

function changesAfter(
  previous: ToolCall,
  update: Fields,
  locations: readonly ToolLocation[],
): readonly FileChange[] {
  const named = [update.content, update.rawOutput, update.diff]
  if (named.every((value) => value === undefined)) return previous.changes
  const found = distinctChanges(named.flatMap(fileChanges))
  return found.length === 0 ? previous.changes : withKnownLines(found, locations)
}

function readableArguments(input: unknown): unknown {
  const fields = record(input)
  if (fields === null || Object.keys(fields).length !== 1) return input
  if (typeof fields.operation !== 'string') return input
  try {
    return record(JSON.parse(fields.operation)) ?? input
  } catch {
    return input
  }
}

export function toolCallAfter(
  id: string,
  update: Fields,
  known: ToolCall | undefined,
  at: number | undefined,
): ToolCall {
  const previous = known ?? { id, ...EMPTY, startedAt: at }
  const status = Object.hasOwn(update, 'status') ? toolStatus(update.status) : previous.status
  const located = [update.locations, update.location].flatMap(locationsIn)
  const locations = located.length === 0 ? previous.locations : located
  const kind = firstText(update.kind) ?? previous.kind
  const output = outputOf(update, kind)
  const terminals = terminalsIn(update.content)
  return {
    ...previous,
    title: firstText(update.title) ?? previous.title,
    name: firstText(update.name) ?? previous.name,
    kind,
    status,
    input: readableArguments(update.rawInput ?? update.input ?? previous.input),
    locations,
    changes: changesAfter(previous, update, locations),
    images: imagesAfter(previous.images, [update.content, update.rawOutput]),
    ...(output === null ? {} : keepEnd(output)),
    exitCode: exitCodeOf(update) ?? previous.exitCode,
    terminals: terminals.length === 0 ? previous.terminals : terminals,
    endedAt: settled(status) ? (previous.endedAt ?? at) : undefined,
  }
}

export function toolCallAfterChunk(call: ToolCall, update: Fields): ToolCall {
  const text =
    [update.content, update.output, update.rawOutput, update.chunk]
      .map(textInside)
      .find((value) => value !== null) ?? ''
  const terminals = terminalsIn(update.content)
  const kept = keepEnd(call.output + text)
  return {
    ...call,
    output: kept.output,
    outputCut: call.outputCut || kept.outputCut,
    changes: distinctChanges([...call.changes, ...fileChanges(update.content)]),
    images: imagesWith(call.images, update.content),
    terminals: terminals.length === 0 ? call.terminals : terminals,
  }
}
