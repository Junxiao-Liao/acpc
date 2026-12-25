import { type References, reader } from './splitMarkdown'

type Token = ReturnType<typeof reader.parse>[number]
type Mark = { sign: string; length: number }
type Marks = { open: readonly Mark[]; unused: number }

const MASK = '\u0001'
const MASKED =
  /\\[\s\S]|(?<!`)(`+)(?!`)[\s\S]*?(?<!`)\1(?!`)|(?<=\])\((?:[^()\s]|\([^()\s]*\))*(?:\s+"[^"\n]*")?\)|https?:\/\/(?:[^\s()*]|\([^\s()*]*\))+/g
const OPEN_CODE = /(?<!`)(`+)(?!`)/
const HALF_LINK =
  /(?<!\w)!?\[(?<text>[^[\]]*)(?:\](?:\([^()]*(?:\([^()]*\)[^()]*)*(?:\([^()]*)?)?)?$/
const HALF_TASK = /^\[[ xX]?\]?$/
const MARK_RUN = /\*+|_+|~+/g
const HALF_LINE =
  /(?:^|\n)(?:[ \t>#*_+=-]|\d{1,9}[.)](?=\s))*(?:\d{1,9}[.)]|(?<=\n[ \t]*)\d{1,2})?$/
const HALF_TABLE = /^ {0,3}\|[^\n]*(?:\n[ \t|:-]*)?$/
const WORD = /[\p{L}\p{N}]/u

const masked = (text: string): string => text.replace(MASKED, (part) => MASK.repeat(part.length))

const isSpace = (letter: string | undefined): boolean => letter === undefined || /\s/.test(letter)

function closing(open: readonly Mark[], sign: string, length: number): Marks {
  const last = open.at(-1)
  if (last === undefined || last.sign !== sign || length === 0) return { open, unused: length }
  const rest = open.slice(0, -1)
  if (last.length > length)
    return { open: [...rest, { sign, length: last.length - length }], unused: 0 }
  return closing(rest, sign, length - last.length)
}

function openMarks(text: string): { open: readonly Mark[]; end: number } {
  let open: readonly Mark[] = []
  for (const { 0: run, index } of text.matchAll(MARK_RUN)) {
    const before = text[index - 1]
    const after = text[index + run.length]
    const sign = run[0]
    const insideWord = WORD.test(before ?? '')
    const closes = !isSpace(before) && !(sign === '_' && WORD.test(after ?? ''))
    const marks: Marks = closes ? closing(open, sign, run.length) : { open, unused: run.length }
    if (after === undefined) return { open: marks.open, end: text.length - marks.unused }
    const opens = !isSpace(after) && !insideWord && marks.unused > 0 && run !== '~'
    open = opens ? [...marks.open, { sign, length: marks.unused }] : marks.open
  }
  return { open, end: text.length }
}

function closedText(text: string, code: string): string {
  const half = HALF_LINK.exec(masked(text))
  const shown =
    half === null
      ? text
      : text.slice(0, half.index) +
        text.slice(half.index).replace(/^!?\[/, '').slice(0, half.groups?.text.length)
  const { open, end } = openMarks(masked(shown) + (code === '' ? '' : MASK))
  const written = (shown.slice(0, end) + code).trimEnd()
  return (
    written +
    open
      .map(({ sign, length }) => sign.repeat(length))
      .toReversed()
      .join('')
  )
}

function closedInline(text: string): string {
  if (HALF_TASK.test(text)) return ''
  const code = OPEN_CODE.exec(masked(text))
  if (code === null) return closedText(text, '')
  const [marks] = code
  const body = text.slice(code.index + marks.length).replace(/`+$/, '')
  return closedText(text.slice(0, code.index), body === '' ? '' : marks + body + marks)
}

const lastLeaf = (tokens: readonly Token[]): Token | undefined =>
  tokens.findLast(
    ({ nesting, type, content }) => nesting === 0 && (type !== 'inline' || content !== ''),
  )

export function growingTokens(source: string, references: References): Token[] {
  const tokens = reader.parse(source, { references })
  if (lastLeaf(tokens)?.type === 'fence') return tokens
  const settled = HALF_TABLE.test(source) ? '' : source.replace(HALF_LINE, '')
  const shown = settled === source ? tokens : reader.parse(settled, { references })
  const last = lastLeaf(shown)
  if (last?.type === 'inline') {
    const closed = closedInline(last.content).replace(HALF_TASK, '')
    if (closed !== last.content)
      last.children = reader.parseInline(closed, { references })[0]?.children ?? []
  }
  return shown
}
