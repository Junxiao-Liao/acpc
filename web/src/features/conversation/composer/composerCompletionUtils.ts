import { STRINGS } from '../../../strings'
import type { SlashCommandMatch, SlashCommandSpec } from '../slashCommands'
import type { ComposerBuiltinCommand } from './Composer'

export type AtToken = {
  start: number
  end: number
  query: string
}

export const BUILTIN_COMMANDS: Record<ComposerBuiltinCommand, SlashCommandSpec> = {
  connect: {
    name: '/connect',
    aliases: ['/harnesses', '/login'],
    description: STRINGS.chat.composer.builtinDescriptions.connect,
  },
  tiers: {
    name: '/tiers',
    aliases: ['/tier', '/fusion', '/model', '/effort'],
    description: STRINGS.chat.composer.builtinDescriptions.tiers,
  },
  bridge: {
    name: '/bridge',
    description: STRINGS.chat.composer.builtinDescriptions.bridge,
  },
}

export function coarsePointer(): boolean {
  return typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)').matches
}

function whitespace(char: string | undefined): boolean {
  return char !== undefined && /\s/u.test(char)
}

export function atTokenAtCursor(text: string, cursor: number): AtToken | undefined {
  const position = Math.min(cursor, text.length)
  let start = 0
  for (let index = position - 1; index >= 0; index -= 1) {
    if (whitespace(text[index])) {
      start = index + 1
      break
    }
  }
  if (text[start] !== '@') return undefined
  let end = position
  while (end < text.length && !whitespace(text[end])) end += 1
  return { start, end, query: text.slice(start + 1, position) }
}

export function slashLabel(item: SlashCommandMatch): string {
  const aliases = [...item.aliases]
  if (item.matchedAlias !== undefined) {
    const index = aliases.indexOf(item.matchedAlias)
    if (index >= 0) aliases.splice(index, 1)
    aliases.unshift(item.matchedAlias)
  }
  const base =
    aliases.length === 0 ? item.displayToken : `${item.displayToken} (${aliases.join(', ')})`
  return item.inputHint === undefined ? base : `${base} ${item.inputHint}`
}

export function slashSource(item: SlashCommandMatch): string {
  const source = item.source
  return source.kind === 'builtin' ? STRINGS.common.brand : source.harness
}
