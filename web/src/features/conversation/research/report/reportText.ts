import type { MarkdownItInstance } from '../../markdown/markdownConfig'
import { reader } from '../../markdown/splitMarkdown'
import type { Citation } from '../researchTypes'

type Token = ReturnType<MarkdownItInstance['parse']>[number]

export type ReportHeading = { id: string; text: string; level: number }

export type ReportText = {
  tokens: readonly Token[]
  headings: readonly ReportHeading[]
  lead: string
}

export const CITATION = 'citation'

const MARK = /\[(\d+)[?!]?\]/g
const HEADING_LEVELS: Readonly<Record<string, number>> = { h1: 1, h2: 2, h3: 3 }

const plainText = (inline: Token | undefined): string =>
  (inline?.children ?? [])
    .map(({ type, content }) =>
      type === 'text' || type === 'code_inline' ? content : type.endsWith('break') ? ' ' : '',
    )
    .join('')
    .replace(/\s+(?=[.,;:!?)]|$)/g, '')
    .replace(/\s+/g, ' ')
    .trim()

const withoutTitle = (tokens: readonly Token[]): readonly Token[] =>
  tokens[0]?.type === 'heading_open' && tokens[0].tag === 'h1' ? tokens.slice(3) : tokens

function withoutNote(tokens: readonly Token[], citations: readonly Citation[]): readonly Token[] {
  const parts =
    tokens[1]?.children?.filter(({ content, nesting }) => content !== '' || nesting) ?? []
  const isNote =
    tokens[0]?.type === 'paragraph_open' &&
    parts.length === 3 &&
    parts[0].type === 'em_open' &&
    parts[2].type === 'em_close'
  const unchecked = citations.every(({ state }) => state === 'not_checked')
  return isNote && unchecked ? tokens.slice(3) : tokens
}

function withoutSources(tokens: readonly Token[], sources: number): readonly Token[] {
  const heading = tokens.findLastIndex(
    ({ type, tag, level }) => type === 'heading_open' && tag === 'h2' && level === 0,
  )
  const list = tokens.slice(heading + 3)
  const entries = list.filter(({ type, level }) => type === 'list_item_open' && level === 1).length
  const written = list[0]?.type === 'ordered_list_open' && entries === sources
  return heading !== -1 && sources > 0 && written ? tokens.slice(0, heading) : tokens
}

const changed = (token: Token, fields: Partial<Token>): Token =>
  Object.assign(Object.create(Object.getPrototypeOf(token)) as Token, token, fields)

function markReader(citations: readonly Citation[]) {
  let position = 0
  const partsOf = (token: Token): Token[] => {
    const parts: Token[] = []
    let read = 0
    const addText = (end: number) => {
      if (end > read) parts.push(changed(token, { content: token.content.slice(read, end) }))
    }
    for (const mark of token.content.matchAll(MARK)) {
      if (citations[position]?.source !== Number(mark[1])) continue
      addText(mark.index)
      parts.push(changed(token, { type: CITATION, content: mark[0], meta: { position } }))
      read = mark.index + mark[0].length
      position += 1
    }
    addText(token.content.length)
    return parts
  }
  return (token: Token): Token =>
    token.type === 'inline'
      ? changed(token, {
          children: (token.children ?? []).flatMap((child) =>
            child.type === 'text' ? partsOf(child) : [child],
          ),
        })
      : token
}

function headingsIn(tokens: readonly Token[]): ReportHeading[] {
  return tokens.flatMap((token, index) => {
    const level = HEADING_LEVELS[token.tag]
    if (token.type !== 'heading_open' || token.level !== 0 || level === undefined) return []
    const id = `report-section-${String(index)}`
    token.attrSet('id', id)
    return [{ id, text: plainText(tokens[index + 1]), level }]
  })
}

function leadOf(tokens: readonly Token[]): string {
  const start = tokens.findIndex(({ type, level }) => type === 'paragraph_open' && level === 0)
  return plainText(start === -1 ? undefined : tokens[start + 1])
}

export function readReport(text: string, citations: readonly Citation[]): ReportText {
  const sources = Math.max(0, ...citations.map(({ source }) => source))
  const body = withoutNote(withoutTitle(reader.parse(text, {})), citations)
  const tokens = withoutSources(body, sources).map(markReader(citations))
  return { tokens, headings: headingsIn(tokens), lead: leadOf(tokens) }
}
