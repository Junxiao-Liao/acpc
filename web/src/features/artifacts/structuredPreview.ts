import { STRINGS } from '../../strings'

export function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

const MOST_ROWS = 10_000
const MOST_CELLS = 200_000
const MOST_NODES = 10_000

type CsvField = {
  value: string
  index: number
}

type CsvRecord = {
  cells: string[]
  index: number
}

function newlineLength(source: string, index: number): number {
  if (source[index] === '\r') return source[index + 1] === '\n' ? 2 : 1
  return source[index] === '\n' ? 1 : 0
}

const SEPARATORS = [',', ';', '\t']

const countIn = (text: string, part: string): number => text.split(part).length - 1

function separatorOf(source: string): string {
  const [firstLine = ''] = source.trimStart().split(/\r\n?|\n/, 1)
  const outsideQuotes = firstLine.replace(/"(?:[^"]|"")*"/g, '')
  return SEPARATORS.reduce((best, separator) =>
    countIn(outsideQuotes, separator) > countIn(outsideQuotes, best) ? separator : best,
  )
}

function endOfField(source: string, start: number, separator: string): number {
  let index = start
  while (index < source.length && source[index] !== separator && newlineLength(source, index) === 0)
    index += 1
  return index
}

function parseUnquotedField(source: string, start: number, separator: string): CsvField {
  const index = endOfField(source, start, separator)
  return { value: source.slice(start, index).trim(), index }
}

function parseQuotedField(source: string, start: number, separator: string): CsvField {
  let index = start + 1
  let value = ''
  while (index < source.length) {
    if (source[index] !== '"') {
      value += source[index]
      index += 1
      continue
    }
    if (source[index + 1] === '"') {
      value += '"'
      index += 2
      continue
    }
    return { value, index: endOfField(source, index + 1, separator) }
  }
  return { value, index }
}

function parseRecord(source: string, start: number, separator: string): CsvRecord {
  const cells: string[] = []
  let index = start
  for (;;) {
    const parse = source[index] === '"' ? parseQuotedField : parseUnquotedField
    const field = parse(source, index, separator)
    cells.push(field.value)
    index = field.index
    if (source[index] === separator) {
      index += 1
      continue
    }
    index += newlineLength(source, index)
    break
  }
  return { cells, index }
}

function parseCsv(source: string): string[][] {
  const separator = separatorOf(source)
  const rows: string[][] = []
  let index = 0
  while (index < source.length) {
    const record = parseRecord(source, index, separator)
    if (record.cells.length !== 1 || record.cells[0] !== '') rows.push(record.cells)
    if (record.index === index) break
    index = record.index
  }
  return rows
}

function rowsWithinBounds(rows: readonly string[][]): readonly string[][] {
  let cells = 0
  for (const [index, row] of rows.entries()) {
    cells += row.length
    if (index === MOST_ROWS || cells > MOST_CELLS) return rows.slice(0, index)
  }
  return rows
}

const HEADING = { start: '<th scope="col">', end: '</th>' }
const CELL = { start: '<td>', end: '</td>' }

function rowHtml({ start, end }: typeof CELL, cells: readonly string[], columns: number): string {
  const filled = cells.map((cell) => `${start}${escapeHtml(cell)}${end}`).join('')
  const missing = columns - cells.length
  return `<tr>${filled}${missing === 0 ? '' : `<td colspan="${missing}"></td>`}</tr>`
}

export function renderCsvHtml(source: string): string {
  const [header, ...body] = parseCsv(source)
  if (header === undefined) return STRINGS.chat.artifacts.emptyCsvHtml
  const shown = rowsWithinBounds(body)
  const columns = shown.reduce((most, row) => Math.max(most, row.length), header.length)
  const rows = shown.map((row) => rowHtml(CELL, row, columns)).join('')
  const more = body.length - shown.length
  const rest =
    more === 0
      ? ''
      : `<tfoot><tr><td colspan="${columns}">${STRINGS.chat.artifacts.moreInSource(more)}</td></tr></tfoot>`
  return `<table><thead>${rowHtml(HEADING, header, columns)}</thead><tbody>${rows}</tbody>${rest}</table>`
}

type Room = { nodes: number }

function renderJsonList(
  summary: string,
  entries: readonly (readonly [string, unknown])[],
  depth: number,
  room: Room,
): string {
  const items: string[] = []
  for (const [label, entry] of entries) {
    if (room.nodes === 0) break
    room.nodes -= 1
    items.push(`<li>${renderJsonNode(entry, label, depth + 1, room)}</li>`)
  }
  const more = entries.length - items.length
  if (more > 0) items.push(`<li><p>${STRINGS.chat.artifacts.moreInSource(more)}</p></li>`)
  return `<details open><summary>${escapeHtml(summary)}</summary><ul>${items.join('')}</ul></details>`
}

function renderJsonNode(value: unknown, label: string | null, depth: number, room: Room): string {
  if (typeof value !== 'object' || value === null || depth >= 6) {
    const prefix = label === null ? '' : `<strong>${escapeHtml(label)}:</strong> `
    return `<p>${prefix}<code>${escapeHtml(JSON.stringify(value))}</code></p>`
  }
  const isList = Array.isArray(value)
  const entries = isList
    ? value.map((entry, index) => [`[${index}]`, entry] as const)
    : Object.entries(value)
  const { arraySummary, objectSummary, labeledSummary } = STRINGS.chat.artifacts
  const summary =
    label === null
      ? (isList ? arraySummary : objectSummary)(entries.length)
      : labeledSummary(label, entries.length)
  return renderJsonList(summary, entries, depth, room)
}

export function renderJsonHtml(source: string): string {
  const parsed: unknown = JSON.parse(source)
  return renderJsonNode(parsed, null, 0, { nodes: MOST_NODES })
}
