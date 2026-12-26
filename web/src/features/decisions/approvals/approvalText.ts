import { STRINGS } from '../../../strings'
import { shortPath } from '../../conversation/steps/callDetails'
import { shownTool, toolName } from '../../conversation/steps/toolNames'
import { type ApprovalContent, contentOf } from './approvalContent'
import type { PermissionCard } from './permissions'

const TEXT = STRINGS.chat.permission

const FETCH_TITLE = /^(?:web[ _]?)?fetch(?:ing)?\b(?::? (?<address>https?:\/\/\S+)$)?/i

const ADDRESS_LINE = /^url: (?<address>https?:\/\/\S+)\n?/m

const SHORT_NOTE_LENGTH = 200

const ASKED_ACTIONS: Record<string, keyof typeof TEXT.ask> = {
  read: 'read',
  edit: 'edit',
  write: 'edit',
  create: 'create',
  delete: 'delete',
  move: 'move',
}

const unique = (values: readonly string[]): string[] => [...new Set(values)]

const argumentsOf = ({ content }: PermissionCard): string =>
  contentOf(content, 'arguments')
    .map(({ fields }) => fields.text)
    .join('\n')

export function askedAddress(card: PermissionCard): string | undefined {
  const fetches = FETCH_TITLE.exec(card.title)
  if (fetches === null && !card.allowsWebForResearch) return undefined
  return ADDRESS_LINE.exec(argumentsOf(card))?.groups?.address ?? fetches?.groups?.address
}

const PART_OF_A_PATH = /[\p{L}\p{N}._\-/\\]/u

function mentionsPath(text: string, path: string): boolean {
  if (path === '') return false
  const [first, ...rest] = text.split(path)
  return rest.some((after, index) => {
    const before = index === 0 ? first : rest[index - 1]
    return !PART_OF_A_PATH.test(before.slice(-1)) && !PART_OF_A_PATH.test(after.slice(0, 1))
  })
}

function withoutFolder(text: string, folder: string | undefined): string {
  const root = folder?.replace(/[\\/]+$/, '')
  return root === undefined || root === ''
    ? text
    : ['/', '\\'].reduce((shown, separator) => shown.replaceAll(root + separator, ''), text)
}

function askedFiles({ content, title }: PermissionCard, folder: string | undefined) {
  const changed = unique(contentOf(content, 'change').map(({ path }) => path)).filter(Boolean)
  const places = contentOf(content, 'path')
  const paths = changed.length > 0 ? changed : unique(places.map(({ path }) => path))
  const action = changed.length > 0 ? 'edit' : ASKED_ACTIONS[places[0]?.action ?? '']
  if (paths.length === 0 || action === undefined) return undefined
  if (paths.some((path) => mentionsPath(title, path))) return withoutFolder(title, folder)
  const first = shortPath(paths[0], folder)
  return TEXT.ask[action](
    paths.length === 1 ? first : STRINGS.steps.moreFiles(first, paths.length - 1),
  )
}

function askedTool({ content, title }: PermissionCard): string | undefined {
  const named = contentOf(content, 'arguments').find(({ tool }) => tool !== undefined)?.tool
  const tool = named === undefined ? toolName(title) : shownTool(named)
  return tool === undefined ? undefined : TEXT.ask.use(tool)
}

function requested(card: PermissionCard, folder: string | undefined): string {
  if (contentOf(card.content, 'command').length > 0) return TEXT.runCommand
  if (askedAddress(card) !== undefined) return TEXT.openPage
  return askedFiles(card, folder) ?? askedTool(card) ?? withoutFolder(card.title, folder)
}

export const approvalHeading = (card: PermissionCard, folder: string | undefined): string =>
  TEXT.question(requested(card, folder))

const words = (text: string): string => text.split(/\s+/).join(' ').trim()

function titleBesideHeading(
  card: PermissionCard,
  heading: string,
  folder: string | undefined,
): string | undefined {
  const { title, content } = card
  const commands = contentOf(content, 'command').map(({ command }) => command.text)
  const shown = words([heading, ...commands].join('\n'))
  const plain = words(withoutFolder(title.replace(/^`|`$|…$/g, ''), folder))
  const address = askedAddress(card)
  const namesAddress = address !== undefined && FETCH_TITLE.exec(title)?.groups?.address === address
  return namesAddress || shown.includes(plain) ? undefined : title
}

const isShortNote = (item: ApprovalContent): boolean =>
  item.type === 'text' &&
  item.text.omitted === 0 &&
  item.text.text.length <= SHORT_NOTE_LENGTH &&
  !item.text.text.trim().includes('\n')

export const approvalNotes = (
  card: PermissionCard,
  heading: string,
  folder: string | undefined,
): Array<string | undefined> => [
  titleBesideHeading(card, heading, folder),
  ...contentOf(card.content.filter(isShortNote), 'text').map(({ text }) => text.text),
]

const withoutAddress = (item: ApprovalContent): ApprovalContent =>
  item.type === 'arguments'
    ? { ...item, fields: { ...item.fields, text: item.fields.text.replace(ADDRESS_LINE, '') } }
    : item

const saysNothing = (item: ApprovalContent): boolean =>
  item.type === 'arguments' && item.fields.omitted === 0 && item.fields.text.trim() === ''

export function contentBesideHeading(
  card: PermissionCard,
  heading: string,
  folder: string | undefined,
): ApprovalContent[] {
  const toldByHeading = (item: ApprovalContent): boolean =>
    item.type === 'path' &&
    contentOf(card.content, 'path').length === 1 &&
    mentionsPath(heading.replace(/\?$/, ''), shortPath(item.path, folder)) &&
    heading.toLowerCase().includes(item.action ?? '')
  const content = askedAddress(card) === undefined ? card.content : card.content.map(withoutAddress)
  return content.filter((item) => !isShortNote(item) && !saysNothing(item) && !toldByHeading(item))
}

export function lastingChoice(card: PermissionCard, folder: string | undefined): string {
  const { allowsWebForResearch, alwaysAppliesTo, title } = card
  if (allowsWebForResearch) return TEXT.webForResearch
  if (alwaysAppliesTo === undefined) return TEXT.alwaysThisSession
  return TEXT.alwaysAllow(
    toolName(alwaysAppliesTo) ??
      (alwaysAppliesTo === title ? TEXT.remembered(withoutFolder(title, folder)) : alwaysAppliesTo),
  )
}
