import { STRINGS } from '../../strings'
import { commandOf, pathsOf, queryOf, shortPath, stepKind } from '../conversation/steps/callDetails'
import { shownTool, toolName } from '../conversation/steps/toolNames'
import type { ToolCall } from '../conversation/timeline/toolCall'
import { firstText, record } from '../conversation/timeline/values'
import type { PermissionCard } from './permissions'

const TEXT = STRINGS.chat.permission

const SHELLS = /^(?:.*\/)?(?:sh|bash|zsh|dash|fish|cmd|powershell|pwsh)$/

const SHELL_OPERATORS = /[;&|<>`\n"'\\]|\$\(/

const PLAIN_WORD = /^[\w.][\w.-]*$/

function namedFiles(call: ToolCall, folder: string | undefined): string | undefined {
  const paths = pathsOf(call).map((path) => shortPath(path, folder))
  if (paths.length === 0) return undefined
  return paths.length === 1 ? paths[0] : STRINGS.steps.moreFiles(paths[0], paths.length - 1)
}

const titleOf = ({ title }: PermissionCard): string => {
  const tool = toolName(title)
  return tool === undefined ? title : TEXT.ask.use(tool)
}

function requested(card: PermissionCard, folder: string | undefined): string {
  const { call } = card
  const kind = stepKind(call)
  if (kind === 'run') return TEXT.runCommand
  if (kind === 'use' || kind === 'search') return titleOf(card)
  const object = kind === 'fetch' ? queryOf(call) : namedFiles(call, folder)
  return object === undefined ? titleOf(card) : TEXT.ask[kind](object)
}

export const approvalHeading = (card: PermissionCard, folder: string | undefined): string =>
  TEXT.question(requested(card, folder))

export function headingSaysAll({ call }: PermissionCard, heading: string): boolean {
  const asked = Object.values(record(call.input) ?? {})
  return (
    stepKind(call) === 'fetch' &&
    asked.length === 1 &&
    typeof asked[0] === 'string' &&
    heading === TEXT.question(TEXT.ask.fetch(asked[0]))
  )
}

export function approvalNote(card: PermissionCard, heading: string): string | undefined {
  const described = firstText(record(card.call.input)?.description)
  if (described !== undefined) return described
  if (toolName(card.title) !== undefined) return card.title
  const shown = `${heading}\n${commandOf(card.call) ?? ''}`
  const title = card.title.replace(/^`|`$/g, '')
  return shown.includes(title) || stepKind(card.call) !== 'run' ? undefined : card.title
}

function commandStart(command: string): string | undefined {
  if (SHELL_OPERATORS.test(command)) return undefined
  const [program, next] = command.trim().split(/\s+/)
  if (program === '' || (SHELLS.test(program) && next?.startsWith('-'))) return undefined
  return next !== undefined && PLAIN_WORD.test(next) ? `${program} ${next}` : program
}

function rememberedText(card: PermissionCard, folder: string | undefined): string | undefined {
  const { call } = card
  const kind = stepKind(call)
  if (kind === 'run') return commandStart(commandOf(call) ?? '')
  if (kind !== 'use' && kind !== 'fetch') return TEXT.remembered(requested(card, folder))
  const name = call.name ?? firstText(card.title)
  return name === undefined ? undefined : shownTool(name)
}

export function lastingChoice(card: PermissionCard, folder: string | undefined): string {
  if (card.allowsWebForResearch) return TEXT.webForResearch
  const remembered = rememberedText(card, folder)
  return remembered === undefined ? TEXT.alwaysThisSession : TEXT.alwaysAllow(remembered)
}
