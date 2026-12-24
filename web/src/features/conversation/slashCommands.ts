import type { SessionCommand } from '../../hosted/types'

export { projectSlashState } from './slashState'

export type SlashCommandSpec = {
  name: string
  aliases?: string[]
  description?: string
  inputHint?: string
}

export type SlashCommandSource =
  { kind: 'builtin'; index: number } | { kind: 'harness'; index: number; harness: string }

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
  return (
    previous === '/' ||
    previous === '_' ||
    previous === '-' ||
    previous === '.' ||
    previous === ':' ||
    previous === ' ' ||
    (previous >= 'a' && previous <= 'z' && current >= 'A' && current <= 'Z')
  )
}

function matchPositions(queryChars: string[], keyLower: string[]): number[] | undefined {
  const positions: number[] = []
  let cursor = 0
  for (const wanted of queryChars) {
    const found = keyLower.indexOf(wanted, cursor)
    if (found === -1) return undefined
    positions.push(found)
    cursor = found + 1
  }
  return positions
}

function positionPenalties(
  keyChars: string[],
  positions: number[],
): { gaps: number; consecutive: number; boundaries: number } {
  let gaps = 0
  let consecutive = 0
  let boundaries = 0
  for (const [index, position] of positions.entries()) {
    if (isBoundary(keyChars, position)) boundaries += 1
    if (index === 0) continue
    const distance = position - positions[index - 1]
    if (distance === 1) consecutive += 1
    else gaps += distance - 1
  }
  return { gaps, consecutive, boundaries }
}

function fuzzyScore(query: string, key: string): number | undefined {
  if (query === '') return 0
  const keyLower = Array.from(key.toLowerCase())
  const positions = matchPositions(Array.from(query), keyLower)
  if (positions === undefined) return undefined
  const keyChars = Array.from(key)
  const { gaps, consecutive, boundaries } = positionPenalties(keyChars, positions)
  const contiguous = key.toLowerCase().includes(query)
  const score =
    100 +
    (positions[0] ?? 0) * 4 +
    gaps * 3 +
    Math.floor(keyChars.length / 12) -
    consecutive * 8 -
    boundaries * 10 -
    (contiguous ? 35 : 0)
  return Math.max(1, score)
}

function keyRank(
  query: string,
  keys: string[],
): { prefix: boolean; score: number; keyIndex: number } | undefined {
  let best: { prefix: boolean; score: number; keyIndex: number } | undefined
  for (const [keyIndex, key] of keys.entries()) {
    const candidate = key.startsWith(query)
      ? { prefix: true, score: key.length, keyIndex }
      : (() => {
          const score = fuzzyScore(query, key)
          return score === undefined ? undefined : { prefix: false, score, keyIndex }
        })()
    if (candidate === undefined) continue
    if (
      best === undefined ||
      (candidate.prefix && !best.prefix) ||
      (candidate.prefix === best.prefix &&
        (candidate.score < best.score ||
          (candidate.score === best.score && candidate.keyIndex < best.keyIndex)))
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
    ...(keyIndex > 0 && candidate.keys[keyIndex] !== undefined
      ? { matchedAlias: `/${candidate.keys[keyIndex]}` }
      : {}),
    aliases: candidate.aliases,
    ...(candidate.description !== undefined ? { description: candidate.description } : {}),
    ...(candidate.inputHint !== undefined ? { inputHint: candidate.inputHint } : {}),
  }
}

function buildBuiltinCandidates(builtins: readonly SlashCommandSpec[]): {
  candidates: Candidate[]
  builtinNames: Set<string>
} {
  const builtinNames = new Set<string>()
  const candidates: Candidate[] = []
  for (const [index, spec] of builtins.entries()) {
    const normalized = bareName(spec.name)
    builtinNames.add(normalized)
    const keys = [normalized]
    for (const alias of spec.aliases ?? []) {
      const key = bareName(alias)
      builtinNames.add(key)
      if (key !== '' && !keys.includes(key)) keys.push(key)
    }
    const name = tokenName(spec.name)
    if (name === '') continue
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
  return { candidates, builtinNames }
}

function buildHarnessCandidates(
  harnessCommands: readonly SessionCommand[],
  harness: string,
  builtinNames: ReadonlySet<string>,
): Candidate[] {
  const seen = new Set<string>()
  const candidates: Candidate[] = []
  for (const [index, command] of harnessCommands.entries()) {
    const name = tokenName(command.name)
    const normalized = bareName(command.name)
    if (name === '' || normalized === '' || seen.has(normalized)) continue
    seen.add(normalized)
    const keys =
      harness === ''
        ? [normalized]
        : [normalized, `${harness.toLowerCase()}:${normalized}`].filter(
            (key, idx, list) => list.indexOf(key) === idx,
          )
    const displayName = builtinNames.has(normalized) && harness !== '' ? `${harness}:${name}` : name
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
  return candidates
}

function rankCandidates(query: string, candidates: readonly Candidate[]): SlashCommandMatch[] {
  const ranked: Array<{
    category: number
    score: number
    harnessAfter: boolean
    order: number
    keyIndex: number
    candidate: Candidate
  }> = []
  for (const candidate of candidates) {
    const rank = keyRank(query, candidate.keys)
    if (rank === undefined) continue
    ranked.push({
      category: rank.prefix && candidate.builtin ? 0 : rank.prefix ? 1 : 2,
      score: rank.score,
      harnessAfter: !candidate.builtin,
      order: candidate.order,
      keyIndex: rank.keyIndex,
      candidate,
    })
  }
  ranked.sort(
    (left, right) =>
      left.category - right.category ||
      left.score - right.score ||
      Number(left.harnessAfter) - Number(right.harnessAfter) ||
      left.keyIndex - right.keyIndex ||
      left.order - right.order,
  )
  return ranked.map(({ candidate, keyIndex }) => candidateOutput(candidate, keyIndex))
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
  const { candidates: builtinCandidates, builtinNames } = buildBuiltinCandidates(builtins)
  const candidates = [
    ...builtinCandidates,
    ...buildHarnessCandidates(harnessCommands, harness, builtinNames),
  ]
  if (query === '') return candidates.map((candidate) => candidateOutput(candidate, 0))
  return rankCandidates(query, candidates)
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
