import { STRINGS } from '../strings'

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

function parseCsvRow(line: string): string[] {
  const cells: string[] = []
  let current = ''
  let inQuotes = false
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i]
    if (inQuotes) {
      if (ch === '"' && line[i + 1] === '"') {
        current += '"'
        i += 1
      } else if (ch === '"') {
        inQuotes = false
      } else {
        current += ch
      }
    } else if (ch === '"') {
      inQuotes = true
    } else if (ch === ',') {
      cells.push(current.trim())
      current = ''
    } else {
      current += ch
    }
  }
  cells.push(current.trim())
  return cells
}

export function renderCsvHtml(source: string): string {
  const lines = source
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line !== '')
    .slice(0, 200)
  if (lines.length === 0) return STRINGS.chat.artifacts.emptyCsvHtml
  const rows = lines.map(parseCsvRow)
  const header = rows[0]
  const body = rows.slice(1)
  const headHtml = `<thead><tr>${header.map((cell) => `<th scope="col">${escapeHtml(cell)}</th>`).join('')}</tr></thead>`
  const bodyHtml = `<tbody>${body
    .map((row) => `<tr>${header.map((_, idx) => `<td>${escapeHtml(row[idx] ?? '')}</td>`).join('')}</tr>`)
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
    const summary = label === null ? STRINGS.chat.artifacts.arraySummary(value.length) : STRINGS.chat.artifacts.labeledSummary(label, value.length)
    const items = value
      .slice(0, 100)
      .map((entry, idx) => `<li>${renderJsonNode(entry, `[${idx}]`, depth + 1)}</li>`)
      .join('')
    return `<details open><summary>${escapeHtml(summary)}</summary><ul>${items}</ul></details>`
  }
  const entries = Object.entries(value as Record<string, unknown>).slice(0, 100)
  const summary = label === null ? STRINGS.chat.artifacts.objectSummary(entries.length) : STRINGS.chat.artifacts.labeledSummary(label, entries.length)
  const items = entries.map(([key, entry]) => `<li>${renderJsonNode(entry, key, depth + 1)}</li>`).join('')
  return `<details open><summary>${escapeHtml(summary)}</summary><ul>${items}</ul></details>`
}

export function renderJsonHtml(source: string): string {
  const parsed: unknown = JSON.parse(source)
  return renderJsonNode(parsed, null, 0)
}
