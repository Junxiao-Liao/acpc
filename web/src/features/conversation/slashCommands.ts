import type { SessionCommand, SessionEvent } from '../../hosted/types'

export type SlashCommandSpec = {
  name: string
  aliases?: string[]
  description?: string
  inputHint?: string
}

export type SlashCommandSource =
  | { kind: 'builtin'; index: number }
  | { kind: 'harness'; index: number; harness: string }

export type SlashCommandMatch = {
  source: SlashCommandSource
  name: string
  displayToken: string
  dispatchText: string
  matchedAlias?: string
  aliases: string[]
  description?: string
  inputHint?: string
}

type Candidate = {
  source: SlashCommandSource
  name: string
  keys: string[]
  displayToken: string
  dispatchText: string
  aliases: string[]
  description?: string
  inputHint?: string
  order: number
  builtin: boolean
}

function bareName(value: string): string {
  return value.trim().replace(/^\/+/, '').toLowerCase()
}

function tokenName(value: string): string {
  return value.trim().replace(/^\/+/, '')
}

function isBoundary(chars: string[], index: number): boolean {
  if (index === 0) return true
  const previous = chars[index - 1]
  const current = chars[index]
  return previous === '/' || previous === '_' || previous === '-' || previous === '.' || previous === ':' || previous === ' '
    || (previous >= 'a' && previous <= 'z' && current >= 'A' && current <= 'Z')
}

function fuzzyScore(query: string, key: string): number | undefined {
  if (query === '') return 0
  const queryChars = Array.from(query)
  const keyLower = Array.from(key.toLowerCase())
  const keyChars = Array.from(key)
  const positions: number[] = []
  let cursor = 0
  for (const wanted of queryChars) {
    let found: number | undefined
    while (cursor < keyLower.length) {
      if (keyLower[cursor] === wanted) {
        found = cursor
        cursor += 1
        break
      }
      cursor += 1
    }
    if (found === undefined) return undefined
    positions.push(found)
  }
  let gaps = 0
  let consecutive = 0
  let boundaries = 0
  for (const [index, position] of positions.entries()) {
    if (isBoundary(keyChars, position)) boundaries += 1
    if (index > 0) {
      const distance = position - positions[index - 1]
      if (distance === 1) consecutive += 1
      else gaps += distance - 1
    }
  }
  const contiguous = key.toLowerCase().includes(query)
  let score = 100
    + (positions[0] ?? 0) * 4
    + gaps * 3
    + Math.floor(keyChars.length / 12)
    - consecutive * 8
    - boundaries * 10
  if (contiguous) score -= 35
  return Math.max(1, score)
}

function keyRank(query: string, keys: string[]): { prefix: boolean; score: number; keyIndex: number } | undefined {
  let best: { prefix: boolean; score: number; keyIndex: number } | undefined
  for (const [keyIndex, key] of keys.entries()) {
    const candidate = key.startsWith(query)
      ? { prefix: true, score: key.length, keyIndex }
      : (() => {
          const score = fuzzyScore(query, key)
          return score === undefined ? undefined : { prefix: false, score, keyIndex }
        })()
    if (candidate === undefined) continue
    if (best === undefined
      || (candidate.prefix && !best.prefix)
      || (candidate.prefix === best.prefix && (candidate.score < best.score || (candidate.score === best.score && candidate.keyIndex < best.keyIndex)))
    ) {
      best = candidate
    }
  }
  return best
}

function candidateOutput(candidate: Candidate, keyIndex: number): SlashCommandMatch {
  return {
    source: candidate.source,
    name: candidate.name,
    displayToken: candidate.displayToken,
    dispatchText: candidate.dispatchText,
    ...(keyIndex > 0 && candidate.keys[keyIndex] !== undefined ? { matchedAlias: `/${candidate.keys[keyIndex]}` } : {}),
    aliases: candidate.aliases,
    ...(candidate.description !== undefined ? { description: candidate.description } : {}),
    ...(candidate.inputHint !== undefined ? { inputHint: candidate.inputHint } : {}),
  }
}

export function matchSlashCommands(
  input: string,
  builtins: readonly SlashCommandSpec[],
  harnessCommands: readonly SessionCommand[],
  harnessSlug: string,
): SlashCommandMatch[] {
  if (!input.startsWith('/') || Array.from(input).some((char) => /\s/u.test(char))) return []
  const query = input.replace(/^\/+/, '').toLowerCase()
  const harness = harnessSlug.trim().replace(/^\/+/, '')
  const builtinNames: string[] = []
  for (const spec of builtins) {
    builtinNames.push(bareName(spec.name))
    for (const alias of spec.aliases ?? []) builtinNames.push(bareName(alias))
  }
  const candidates: Candidate[] = []
  for (const [index, spec] of builtins.entries()) {
    const name = tokenName(spec.name)
    if (name === '') continue
    const normalized = bareName(spec.name)
    const keys = [normalized]
    for (const alias of spec.aliases ?? []) {
      const key = bareName(alias)
      if (key !== '' && !keys.includes(key)) keys.push(key)
    }
    candidates.push({
      source: { kind: 'builtin', index },
      displayToken: `/${name}`,
      dispatchText: `/${name}`,
      name,
      keys,
      aliases: [...(spec.aliases ?? [])],
      ...(spec.description !== undefined ? { description: spec.description } : {}),
      ...(spec.inputHint !== undefined ? { inputHint: spec.inputHint } : {}),
      order: index,
      builtin: true,
    })
  }
  const seenHarness: string[] = []
  for (const [index, command] of harnessCommands.entries()) {
    const name = tokenName(command.name)
    if (name === '') continue
    const normalized = bareName(command.name)
    if (normalized === '' || seenHarness.includes(normalized)) continue
    seenHarness.push(normalized)
    const collides = builtinNames.includes(normalized)
    const keys = [normalized]
    if (harness !== '') {
      const qualified = `${harness.toLowerCase()}:${normalized}`
      if (!keys.includes(qualified)) keys.push(qualified)
    }
    const displayName = collides && harness !== '' ? `${harness}:${name}` : name
    candidates.push({
      source: { kind: 'harness', index, harness },
      displayToken: `/${displayName}`,
      dispatchText: `/${name}`,
      name,
      keys,
      aliases: [],
      ...(command.description !== undefined ? { description: command.description } : {}),
      ...(command.input_hint !== undefined ? { inputHint: command.input_hint } : {}),
      order: index,
      builtin: false,
    })
  }
  if (query === '') return candidates.map((candidate) => candidateOutput(candidate, 0))
  const ranked: Array<{ category: number; score: number; harnessAfter: boolean; order: number; keyIndex: number; candidate: Candidate }> = []
  for (const candidate of candidates) {
    const rank = keyRank(query, candidate.keys)
    if (rank === undefined) continue
    const category = rank.prefix && candidate.builtin ? 0 : rank.prefix ? 1 : 2
    ranked.push({
      category,
      score: rank.score,
      harnessAfter: !candidate.builtin,
      order: candidate.order,
      keyIndex: rank.keyIndex,
      candidate,
    })
  }
  ranked.sort((left, right) =>
    left.category - right.category
    || left.score - right.score
    || Number(left.harnessAfter) - Number(right.harnessAfter)
    || left.order - right.order
    || left.keyIndex - right.keyIndex
  )
  return ranked.map(({ candidate, keyIndex }) => candidateOutput(candidate, keyIndex))
}

export function harnessQualifiedCommand(input: string, harnessSlug: string): string | undefined {
  const trimmed = input.trimEnd()
  if (!trimmed.startsWith('/')) return undefined
  const harness = harnessSlug.trim().replace(/^\/+/, '')
  if (harness === '') return undefined
  const match = /^\S+/.exec(trimmed)
  if (match === null) return undefined
  const token = match[0]
  const args = trimmed.slice(token.length).trimStart()
  const bare = token.replace(/^\/+/, '')
  const prefix = `${harness.toLowerCase()}:`
  if (!bare.toLowerCase().startsWith(prefix)) return undefined
  const command = bare.slice(prefix.length).replace(/^\/+/, '')
  if (command === '') return undefined
  return `/${command}${args === '' ? '' : ` ${args}`}`
}

function objectRecord(value: unknown): Record<string, unknown> | undefined {
  return typeof value === 'object' && value !== null ? value as Record<string, unknown> : undefined
}

function parseCommands(value: unknown): SessionCommand[] | undefined {
  if (!Array.isArray(value)) return undefined
  const commands: SessionCommand[] = []
  for (const item of value) {
    const record = objectRecord(item)
    if (record === undefined || typeof record.name !== 'string' || record.name === '') continue
    const description = typeof record.description === 'string' && record.description !== '' ? record.description : undefined
    const input = objectRecord(record.input)
    const nestedInputHint = input?.hint
    const inputHint = typeof record.inputHint === 'string' && record.inputHint !== ''
      ? record.inputHint
      : typeof record.input_hint === 'string' && record.input_hint !== ''
        ? record.input_hint
        : typeof nestedInputHint === 'string' && nestedInputHint !== ''
          ? nestedInputHint
          : undefined
    commands.push({
      name: record.name,
      ...(description !== undefined ? { description } : {}),
      ...(inputHint !== undefined ? { input_hint: inputHint } : {}),
    })
  }
  return commands
}

function scopedRoot(event: SessionEvent, logicalId: string | undefined): boolean {
  return typeof event.session_id !== 'string' || event.session_id === '' || event.session_id === logicalId
}

export function projectSlashState(
  events: readonly SessionEvent[],
  initialCommands: readonly SessionCommand[] | undefined,
  initialHarness: string | undefined,
  logicalId: string | undefined,
): { commands: SessionCommand[]; harness?: string } {
  let commands = [...(initialCommands ?? [])]
  let harness = initialHarness
  let lastBindingIndex = -1
  for (const [index, event] of events.entries()) {
    if (event.kind !== 'harness_bound') continue
    const next = typeof event.harness_id === 'string' && event.harness_id !== '' ? event.harness_id : undefined
    if (next !== undefined) {
      harness = next
      lastBindingIndex = index
    }
  }
  if (harness !== initialHarness) commands = []
  for (const [index, event] of events.entries()) {
    if (index <= lastBindingIndex) continue
    if ((event.kind !== 'agent_update' && event.kind !== 'orchestration_update') || !scopedRoot(event, logicalId)) continue
    const update = objectRecord(event.update)
    if (update?.sessionUpdate !== 'available_commands_update') continue
    const parsed = parseCommands(update.availableCommands ?? update.available_commands)
    if (parsed !== undefined) commands = parsed
  }
  return { commands, ...(harness !== undefined ? { harness } : {}) }
}
