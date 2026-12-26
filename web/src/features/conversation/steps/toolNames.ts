import { STRINGS } from '../../../strings'

const SERVER_TOOL = /^mcp__(?<server>.+?)__(?<tool>.+)$/
const SHOWN_SERVER_TOOL = /^(?<server>[^·]+) · (?<tool>[^\s·]+)$/
const PLAIN_TOOL = /^[a-z][a-z0-9]*(?:_[a-z0-9]+)+$/

const spaced = (name: string): string =>
  name
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .split(/[\s_-]+/)
    .filter((word) => word !== '')
    .map((word) => (/^[A-Z]{2,}$/.test(word) ? word : word.toLowerCase()))
    .join(' ')

const sentence = (text: string): string => `${text.charAt(0).toUpperCase()}${text.slice(1)}`

export function toolName(raw: string): string | undefined {
  const name = raw.trim()
  const parts = (SERVER_TOOL.exec(name) ?? SHOWN_SERVER_TOOL.exec(name))?.groups
  if (parts !== undefined)
    return STRINGS.steps.toolOf(sentence(spaced(parts.tool)), spaced(parts.server))
  return PLAIN_TOOL.test(name) ? sentence(spaced(name)) : undefined
}

export const shownTool = (raw: string): string => toolName(raw) ?? raw
