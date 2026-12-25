import { record } from '../projection/activityProjection'

export type ApprovalText = { text: string; omittedCharacters: number }
export type ApprovalContent =
  | { type: 'command'; command: ApprovalText; cwd?: string }
  | { type: 'change'; path: string; diff: ApprovalText }
  | { type: 'arguments'; tool?: string; arguments: ApprovalText }
  | { type: 'path'; path: string; action?: string }
  | { type: 'text'; text: ApprovalText }
  | { type: 'more'; items: number }

function plainText(value: unknown): string {
  return typeof value === 'string' ? value : ''
}

export function optionalText(value: unknown): string | undefined {
  return plainText(value) || undefined
}

function approvalText(value: unknown): ApprovalText {
  const text = record(value)
  return {
    text: plainText(text?.text),
    omittedCharacters: typeof text?.omitted_characters === 'number' ? text.omitted_characters : 0,
  }
}

function approvalItem(value: unknown): ApprovalContent {
  const item = record(value)
  switch (item?.type) {
    case 'command':
      return {
        type: 'command',
        command: approvalText(item.command),
        cwd: optionalText(item.cwd),
      }
    case 'change':
      return { type: 'change', path: plainText(item.path), diff: approvalText(item.diff) }
    case 'arguments':
      return {
        type: 'arguments',
        tool: optionalText(item.tool),
        arguments: approvalText(item.arguments),
      }
    case 'path':
      return { type: 'path', path: plainText(item.path), action: optionalText(item.action) }
    case 'text':
      return { type: 'text', text: approvalText(item.text) }
    default:
      return { type: 'more', items: typeof item?.items === 'number' ? item.items : 1 }
  }
}

export function approvalContent(value: unknown): ApprovalContent[] {
  return Array.isArray(value) ? value.map(approvalItem) : []
}
