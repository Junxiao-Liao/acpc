export type QuotedReply = { excerpt: string; note: string }

export type MessageParts = { replies: readonly QuotedReply[]; text: string }

const isQuoted = (line: string | undefined): boolean => line?.startsWith('>') === true

const quoted = (excerpt: string): string =>
  excerpt
    .split('\n')
    .map((line) => (line === '' ? '>' : `> ${line}`))
    .join('\n')

function endOfQuote(lines: readonly string[], start: number): number {
  const length = lines.slice(start).findIndex((line) => !isQuoted(line))
  return length === -1 ? lines.length : start + length
}

function startsReply(lines: readonly string[], at: number): boolean {
  if (!isQuoted(lines[at])) return false
  const end = endOfQuote(lines, at)
  return lines[end] === '' && end + 1 < lines.length
}

function nextReply(lines: readonly string[], from: number): number | undefined {
  const next = lines.findIndex(
    (_, at) => at >= from && (at === from || lines[at - 1] === '') && startsReply(lines, at),
  )
  return next === -1 ? undefined : next
}

export function readReplies(message: string): MessageParts {
  const lines = message.split('\n')
  const replies: QuotedReply[] = []
  let at: number | undefined = startsReply(lines, 0) ? 0 : undefined
  let noteStart = 0
  while (at !== undefined) {
    const end = endOfQuote(lines, at)
    noteStart = end + 1
    const next = nextReply(lines, noteStart)
    replies.push({
      excerpt: lines
        .slice(at, end)
        .map((line) => line.replace(/^> ?/, ''))
        .join('\n'),
      note: next === undefined ? '' : lines.slice(noteStart, next - 1).join('\n'),
    })
    at = next
  }
  return { replies, text: lines.slice(noteStart).join('\n') }
}

export function writeReplies({ replies, text }: MessageParts): string {
  const parts = replies.map(({ excerpt, note }) =>
    note === '' ? `${quoted(excerpt)}\n\n` : `${quoted(excerpt)}\n\n${note}\n\n`,
  )
  return `${parts.join('')}${text}`
}

export function withReply({ replies, text }: MessageParts, excerpt: string): MessageParts {
  const last = replies.at(-1)
  const added = { excerpt, note: '' }
  if (last === undefined) return { replies: [added], text }
  return { replies: [...replies.slice(0, -1), { ...last, note: text.trim() }, added], text: '' }
}

export function withoutReply({ replies, text }: MessageParts, index: number): MessageParts {
  const kept = replies.filter((_, at) => at !== index)
  const last = kept.at(-1)
  if (index !== replies.length - 1 || last === undefined) return { replies: kept, text }
  return {
    replies: [...kept.slice(0, -1), { ...last, note: '' }],
    text: [last.note, text].filter((part) => part !== '').join('\n\n'),
  }
}

export function withNote(parts: MessageParts, index: number, note: string): MessageParts {
  return {
    ...parts,
    replies: parts.replies.map((reply, at) => (at === index ? { ...reply, note } : reply)),
  }
}
