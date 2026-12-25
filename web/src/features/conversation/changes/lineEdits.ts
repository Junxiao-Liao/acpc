export type Edit = { kind: 'same' | 'added' | 'removed'; text: string }

type Furthest = { limit: number; steps: Int32Array[] }

const MAX_STEPS = 800

const editsOf = (kind: Edit['kind'], lines: readonly string[]): Edit[] =>
  lines.map((text) => ({ kind, text }))

const comesFromAbove = (reached: Int32Array, limit: number, diagonal: number, steps: number) =>
  diagonal === -steps ||
  (diagonal !== steps && reached[limit + diagonal - 1] < reached[limit + diagonal + 1])

function afterSameLines(
  before: readonly string[],
  after: readonly string[],
  from: number,
  diagonal: number,
): number {
  let x = from
  while (x < before.length && x - diagonal < after.length && before[x] === after[x - diagonal])
    x += 1
  return x
}

function furthestSteps(before: readonly string[], after: readonly string[]): Furthest | null {
  const limit = Math.min(MAX_STEPS, before.length + after.length)
  const reached = new Int32Array(2 * limit + 2)
  const history: Int32Array[] = []
  for (let steps = 0; steps <= limit; steps += 1) {
    history.push(reached.slice())
    for (let diagonal = -steps; diagonal <= steps; diagonal += 2) {
      const from = comesFromAbove(reached, limit, diagonal, steps)
        ? reached[limit + diagonal + 1]
        : reached[limit + diagonal - 1] + 1
      const x = afterSameLines(before, after, from, diagonal)
      reached[limit + diagonal] = x
      if (x >= before.length && x - diagonal >= after.length) return { limit, steps: history }
    }
  }
  return null
}

function shortestEdits(before: readonly string[], after: readonly string[]): Edit[] {
  const furthest = furthestSteps(before, after)
  if (furthest === null) return [...editsOf('removed', before), ...editsOf('added', after)]
  const { limit, steps: history } = furthest
  const edits: Edit[][] = []
  let x = before.length
  let y = after.length
  for (let steps = history.length - 1; steps > 0; steps -= 1) {
    const diagonal = x - y
    const above = comesFromAbove(history[steps], limit, diagonal, steps)
    const previous = above ? diagonal + 1 : diagonal - 1
    const fromX = history[steps][limit + previous]
    const fromY = fromX - previous
    const start = above ? fromX : fromX + 1
    edits.push([
      above ? { kind: 'added', text: after[fromY] } : { kind: 'removed', text: before[fromX] },
      ...editsOf('same', before.slice(start, x)),
    ])
    x = fromX
    y = fromY
  }
  return [...editsOf('same', before.slice(0, x)), ...edits.toReversed().flat()]
}

function commonStart(before: readonly string[], after: readonly string[]): number {
  let count = 0
  while (count < before.length && count < after.length && before[count] === after[count]) count += 1
  return count
}

export function lineEdits(before: readonly string[], after: readonly string[]): Edit[] {
  const start = commonStart(before, after)
  const restBefore = before.slice(start)
  const restAfter = after.slice(start)
  const end = commonStart(restBefore.toReversed(), restAfter.toReversed())
  return [
    ...editsOf('same', before.slice(0, start)),
    ...shortestEdits(
      restBefore.slice(0, restBefore.length - end),
      restAfter.slice(0, restAfter.length - end),
    ),
    ...editsOf('same', restBefore.slice(restBefore.length - end)),
  ]
}
