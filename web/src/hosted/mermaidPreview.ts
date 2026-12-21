import { STRINGS } from '../strings'

function escapeXml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

type NodeItem = { id: string; label: string }
type EdgeItem = { from: string; to: string; label: string }

function parseNodeToken(raw: string): NodeItem {
  const trimmed = raw.trim()
  const bracket = /^([A-Za-z0-9_.-]+)\s*(?:\[\s*"?([^"\]]+)"?\s*\]|\(\s*"?([^")]+)"?\s*\)|\{\s*"?([^"}]+)"?\s*\})$/.exec(trimmed)
  if (bracket !== null) {
    const label = (bracket[2] ?? bracket[3] ?? bracket[4] ?? bracket[1]).trim()
    return { id: bracket[1], label }
  }
  const clean = trimmed.replace(/^["']|["']$/g, '')
  return { id: clean, label: clean }
}

function renderFlowchart(lines: string[], horizontal: boolean): string | null {
  const nodes = new Map<string, NodeItem>()
  const edges: EdgeItem[] = []
  const register = (item: NodeItem) => {
    const existing = nodes.get(item.id)
    if (existing === undefined || (existing.label === existing.id && item.label !== item.id)) {
      nodes.set(item.id, item)
    }
  }
  for (const raw of lines.slice(1)) {
    const line = raw.trim()
    if (line === '' || line.startsWith('%%') || line.startsWith('subgraph') || line === 'end') continue
    const edgeMatch = /^(.+?)\s*(?:-->|-\.->|==>)\s*(?:\|([^|]+)\|\s*)?(.+)$/.exec(line)
    if (edgeMatch !== null) {
      const from = parseNodeToken(edgeMatch[1])
      const to = parseNodeToken(edgeMatch[3])
      register(from)
      register(to)
      edges.push({ from: from.id, to: to.id, label: (edgeMatch[2] ?? '').trim() })
      continue
    }
    if (/^[A-Za-z0-9_.-]+\s*[\[\(\{]/.test(line)) {
      register(parseNodeToken(line))
    }
  }
  const list = Array.from(nodes.values())
  if (list.length === 0) return null

  const boxW = 156
  const boxH = 44
  const gapX = horizontal ? 72 : 36
  const gapY = horizontal ? 36 : 56
  const pad = 28
  const positions = new Map<string, { x: number; y: number }>()
  list.forEach((node, index) => {
    const col = horizontal ? index : index % 2
    const row = horizontal ? 0 : Math.floor(index / 2)
    positions.set(node.id, {
      x: pad + col * (boxW + gapX),
      y: pad + row * (boxH + gapY),
    })
  })
  const cols = horizontal ? list.length : Math.min(2, list.length)
  const rows = horizontal ? 1 : Math.ceil(list.length / 2)
  const width = Math.max(320, pad * 2 + cols * boxW + Math.max(0, cols - 1) * gapX)
  const height = Math.max(120, pad * 2 + rows * boxH + Math.max(0, rows - 1) * gapY)

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}">`,
    `<title>${STRINGS.chat.artifacts.mermaidDiagramTitle}</title>`,
  ]
  for (const edge of edges) {
    const a = positions.get(edge.from)
    const b = positions.get(edge.to)
    if (!a || !b) continue
    const x1 = horizontal ? a.x + boxW : a.x + boxW / 2
    const y1 = horizontal ? a.y + boxH / 2 : a.y + boxH
    const x2 = horizontal ? b.x : b.x + boxW / 2
    const y2 = horizontal ? b.y + boxH / 2 : b.y
    parts.push(`<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" stroke="#5b574f" stroke-width="1.6"/>`)
    parts.push(`<circle cx="${x2}" cy="${y2}" r="3.2" fill="#8b4f2b"/>`)
    if (edge.label !== '') {
      const mx = Math.round((x1 + x2) / 2)
      const my = Math.round((y1 + y2) / 2) - 6
      parts.push(`<text x="${mx}" y="${my}" text-anchor="middle" font-size="11" fill="#5b574f">${escapeXml(edge.label)}</text>`)
    }
  }
  for (const node of list) {
    const pos = positions.get(node.id)
    if (!pos) continue
    const label = node.label.length > 22 ? `${node.label.slice(0, 21)}...` : node.label
    parts.push(`<rect x="${pos.x}" y="${pos.y}" width="${boxW}" height="${boxH}" rx="8" ry="8" fill="#fbfaf6" stroke="#8b4f2b" stroke-width="1.5"/>`)
    parts.push(`<text x="${pos.x + boxW / 2}" y="${pos.y + boxH / 2 + 4}" text-anchor="middle" font-size="12" fill="#231f1a">${escapeXml(label)}</text>`)
  }
  parts.push('</svg>')
  return parts.join('')
}

function renderSequence(lines: string[]): string | null {
  const participants: string[] = []
  const messages: { from: string; to: string; text: string }[] = []
  const ensureParticipant = (name: string) => {
    if (!participants.includes(name)) participants.push(name)
  }
  for (const raw of lines.slice(1)) {
    const line = raw.trim()
    if (line === '' || line.startsWith('%%')) continue
    const partMatch = /^(?:participant|actor)\s+([A-Za-z0-9_.-]+)/i.exec(line)
    if (partMatch !== null) {
      ensureParticipant(partMatch[1])
      continue
    }
    const msgMatch = /^([A-Za-z0-9_.-]+)\s*(?:->>|-->>|->|-->)\s*([A-Za-z0-9_.-]+)\s*:\s*(.*)$/.exec(line)
    if (msgMatch !== null) {
      ensureParticipant(msgMatch[1])
      ensureParticipant(msgMatch[2])
      messages.push({ from: msgMatch[1], to: msgMatch[2], text: msgMatch[3].trim() })
    }
  }
  if (participants.length === 0) return null

  const colStep = 170
  const pad = 32
  const headerH = 34
  const rowStep = 42
  const width = Math.max(360, pad * 2 + (participants.length - 1) * colStep + 140)
  const height = Math.max(150, pad * 2 + headerH + Math.max(1, messages.length) * rowStep + 24)
  const colX = (name: string) => pad + 70 + participants.indexOf(name) * colStep

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}">`,
    `<title>${STRINGS.chat.artifacts.mermaidSequenceDiagramTitle}</title>`,
  ]
  for (const name of participants) {
    const cx = colX(name)
    parts.push(`<rect x="${cx - 56}" y="${pad}" width="112" height="${headerH}" rx="6" ry="6" fill="#fbfaf6" stroke="#8b4f2b" stroke-width="1.5"/>`)
    parts.push(`<text x="${cx}" y="${pad + 21}" text-anchor="middle" font-size="12" fill="#231f1a">${escapeXml(name)}</text>`)
    parts.push(`<line x1="${cx}" y1="${pad + headerH}" x2="${cx}" y2="${height - pad}" stroke="#c8c2b6" stroke-width="1.2"/>`)
  }
  messages.forEach((msg, idx) => {
    const y = pad + headerH + 28 + idx * rowStep
    const x1 = colX(msg.from)
    const x2 = colX(msg.to)
    parts.push(`<line x1="${x1}" y1="${y}" x2="${x2}" y2="${y}" stroke="#231f1a" stroke-width="1.5"/>`)
    parts.push(`<circle cx="${x2}" cy="${y}" r="3" fill="#8b4f2b"/>`)
    const label = msg.text.length > 34 ? `${msg.text.slice(0, 33)}...` : msg.text
    parts.push(`<text x="${Math.round((x1 + x2) / 2)}" y="${y - 7}" text-anchor="middle" font-size="11" fill="#231f1a">${escapeXml(label)}</text>`)
  })
  parts.push('</svg>')
  return parts.join('')
}

export function renderMermaidSvg(source: string): string | null {
  const lines = source
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line !== '' && !line.startsWith('%%'))
  if (lines.length === 0) return null
  const header = lines[0].toLowerCase()
  if (header.startsWith('sequencediagram')) return renderSequence(lines)
  if (
    header.startsWith('flowchart') ||
    header.startsWith('graph') ||
    header.startsWith('statediagram') ||
    header.startsWith('classdiagram') ||
    header.startsWith('erdiagram')
  ) {
    const horizontal = /\b(lr|rl)\b/.test(header)
    return renderFlowchart(lines, horizontal)
  }
  return null
}
