import type { ToolCall } from '../timeline/toolCall'
import { firstText, record, textInside } from '../timeline/values'
import { withoutShell } from './shellWrapper'

export type StepKind =
  'read' | 'search' | 'edit' | 'create' | 'delete' | 'move' | 'run' | 'fetch' | 'use'

const KINDS: Record<string, StepKind> = {
  read: 'read',
  notebookread: 'read',
  search: 'search',
  grep: 'search',
  glob: 'search',
  edit: 'edit',
  write: 'edit',
  create: 'create',
  patch: 'edit',
  apply_patch: 'edit',
  multiedit: 'edit',
  delete: 'delete',
  move: 'move',
  execute: 'run',
  shell: 'run',
  bash: 'run',
  terminal: 'run',
  command: 'run',
  fetch: 'fetch',
  webfetch: 'fetch',
  websearch: 'search',
}

const COMMAND_KEYS = [
  'command',
  'cmd',
  'commandLine',
  'command_line',
  'shellCommand',
  'shell_command',
]
const PATH_KEYS = ['path', 'filePath', 'file_path', 'filepath', 'file', 'notebook_path']
const QUERY_KEYS = ['pattern', 'query', 'url', 'uri']
const TARGET_KEYS = new Set([...PATH_KEYS, ...QUERY_KEYS])

const words = (value: unknown): string | undefined =>
  Array.isArray(value)
    ? firstText(value.map(textInside).filter(Boolean).join(' '))
    : firstText(value)

const named = (input: unknown, keys: readonly string[]): string | undefined => {
  const fields = record(input)
  return keys.map((key) => words(fields?.[key])).find((value) => value !== undefined)
}

const withoutQuotes = (title: string): string => title.trim().replace(/^`([^`]*)`$/, '$1')

export function stepKind(call: ToolCall): StepKind {
  const known =
    KINDS[call.kind?.toLowerCase() ?? ''] ?? KINDS[call.name?.toLowerCase() ?? ''] ?? undefined
  if (known === 'edit' && call.changes.length > 0 && call.changes.every(createsFile))
    return 'create'
  if (known !== undefined) return known
  return named(call.input, COMMAND_KEYS) === undefined ? 'use' : 'run'
}

const createsFile = (change: ToolCall['changes'][number]): boolean =>
  'before' in change && (change.before === null || change.before === '')

export function commandOf(call: ToolCall): string | undefined {
  const command = named(call.input, COMMAND_KEYS) ?? call.terminalCommand
  if (command !== undefined) return command
  return stepKind(call) === 'run' ? firstText(withoutQuotes(call.title)) : undefined
}

export const shownCommand = (call: ToolCall): string => withoutShell(commandOf(call) ?? '')

export function pathsOf(call: ToolCall): string[] {
  const changed = call.changes.map(({ path }) => path).filter((path) => path !== '')
  const located = call.locations.map(({ path }) => path)
  const asked = named(call.input, PATH_KEYS)
  const known = changed.length > 0 ? changed : located.length > 0 ? located : asked ? [asked] : []
  return [...new Set(known)]
}

export const queryOf = (call: ToolCall): string | undefined => named(call.input, QUERY_KEYS)

export const askedPath = (call: ToolCall): string | undefined => named(call.input, PATH_KEYS)

export function inputBeyond(heading: string, input: unknown, folder: string | undefined): unknown {
  const fields = record(input)
  if (fields === null) return input
  const inHeading = ([name, value]: [string, unknown]) =>
    TARGET_KEYS.has(name) &&
    typeof value === 'string' &&
    heading.includes(shortPath(value.trim(), folder))
  return Object.fromEntries(Object.entries(fields).filter((field) => !inHeading(field)))
}

export function shortPath(path: string, folder: string | undefined): string {
  const plain = path.replace(/^file:\/\//, '')
  const root = folder?.replace(/[\\/]+$/, '')
  if (root === undefined || root === '' || !plain.startsWith(root)) return plain
  const rest = plain.slice(root.length)
  return /^[\\/]./.test(rest) ? rest.slice(1) : plain
}

export function withoutFolder(text: string, folder: string | undefined): string {
  const root = folder?.replace(/[\\/]+$/, '')
  return root === undefined || root === ''
    ? text
    : ['/', '\\'].reduce((shown, separator) => shown.replaceAll(root + separator, ''), text)
}
