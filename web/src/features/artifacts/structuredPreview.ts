import { STRINGS } from '../../strings'

export function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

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

function parseCsv(source: string, maxRows = 200): string[][] {
  const separator = separatorOf(source)
  const rows: string[][] = []
  let index = 0
  while (index < source.length && rows.length < maxRows) {
    const record = parseRecord(source, index, separator)
    if (record.cells.length !== 1 || record.cells[0] !== '') rows.push(record.cells)
    if (record.index === index) break
    index = record.index
  }
  return rows
}

export function renderCsvHtml(source: string): string {
  const rows = parseCsv(source)
  if (rows.length === 0) return STRINGS.chat.artifacts.emptyCsvHtml
  const header = rows[0]
  const body = rows.slice(1)
  const headHtml = `<thead><tr>${header.map((cell) => `<th scope="col">${escapeHtml(cell)}</th>`).join('')}</tr></thead>`
  const bodyHtml = `<tbody>${body
    .map(
      (row) =>
        `<tr>${header.map((_, idx) => `<td>${escapeHtml(row[idx] ?? '')}</td>`).join('')}</tr>`,
    )
    .join('')}</tbody>`
  return `<table>${headHtml}${bodyHtml}</table>`
}

function renderJsonNode(value: unknown, label: string | null, depth: number): string {
  const prefix = label === null ? '' : `<strong>${escapeHtml(label)}:</strong> `
  if (value === null) return `<p>${prefix}<code>null</code></p>`
  if (typeof value === 'boolean' || typeof value === 'number') {
    return `<p>${prefix}<code>${escapeHtml(String(value))}</code></p>`
  }
  if (typeof value === 'string') {
    return `<p>${prefix}<code>${escapeHtml(JSON.stringify(value))}</code></p>`
  }
  if (depth >= 6) {
    return `<p>${prefix}<code>${escapeHtml(JSON.stringify(value))}</code></p>`
  }
  if (Array.isArray(value)) {
    const summary =
      label === null
        ? STRINGS.chat.artifacts.arraySummary(value.length)
        : STRINGS.chat.artifacts.labeledSummary(label, value.length)
    const items = value
      .slice(0, 100)
      .map((entry, idx) => `<li>${renderJsonNode(entry, `[${idx}]`, depth + 1)}</li>`)
      .join('')
    return `<details open><summary>${escapeHtml(summary)}</summary><ul>${items}</ul></details>`
  }
  const entries = Object.entries(value as Record<string, unknown>).slice(0, 100)
  const summary =
    label === null
      ? STRINGS.chat.artifacts.objectSummary(entries.length)
      : STRINGS.chat.artifacts.labeledSummary(label, entries.length)
  const items = entries
    .map(([key, entry]) => `<li>${renderJsonNode(entry, key, depth + 1)}</li>`)
    .join('')
  return `<details open><summary>${escapeHtml(summary)}</summary><ul>${items}</ul></details>`
}

export function renderJsonHtml(source: string): string {
  const parsed: unknown = JSON.parse(source)
  return renderJsonNode(parsed, null, 0)
}
