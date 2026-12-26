import { type Fields, firstText, record } from '../../conversation/timeline/values'

export type LimitedText = { text: string; omitted: number; end: string }

export type ApprovalContent =
  | { type: 'command'; command: LimitedText; folder?: string }
  | { type: 'change'; path: string; diff: LimitedText }
  | { type: 'arguments'; tool?: string; fields: LimitedText }
  | { type: 'path'; path: string; action?: string }
  | { type: 'text'; text: LimitedText }
  | { type: 'more'; items: number }

export type ContentOf<Type extends ApprovalContent['type']> = Extract<
  ApprovalContent,
  { type: Type }
>

const plainText = (value: unknown): string => (typeof value === 'string' ? value : '')

function limitedText(value: unknown): LimitedText {
  const fields = record(value)
  const omitted = fields?.omitted_characters
  return {
    text: plainText(fields?.text),
    omitted: typeof omitted === 'number' ? omitted : 0,
    end: plainText(fields?.end),
  }
}

function contentItem(item: Fields): ApprovalContent {
  switch (item.type) {
    case 'command':
      return {
        type: 'command',
        command: limitedText(item.command),
        folder: firstText(item.cwd),
      }
    case 'change':
      return { type: 'change', path: plainText(item.path), diff: limitedText(item.diff) }
    case 'arguments':
      return {
        type: 'arguments',
        tool: firstText(item.tool),
        fields: limitedText(item.arguments),
      }
    case 'path':
      return { type: 'path', path: plainText(item.path), action: firstText(item.action) }
    case 'text':
      return { type: 'text', text: limitedText(item.text) }
    default:
      return { type: 'more', items: typeof item.items === 'number' ? item.items : 1 }
  }
}

export const approvalContent = (value: unknown): ApprovalContent[] =>
  Array.isArray(value) ? value.map((item) => contentItem(record(item) ?? {})) : []

export const contentOf = <Type extends ApprovalContent['type']>(
  content: readonly ApprovalContent[],
  type: Type,
): ContentOf<Type>[] => content.filter((item): item is ContentOf<Type> => item.type === type)
