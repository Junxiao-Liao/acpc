type Shared = { x: number; y: number }
type Chain = Shared & { previous?: Chain }

function linesFoundOnce(lines: readonly string[]): Map<string, number> {
  const places = new Map<string, number>()
  const repeated = new Set<string>()
  lines.forEach((line, index) => {
    if (places.has(line)) repeated.add(line)
    else places.set(line, index)
  })
  for (const line of repeated) places.delete(line)
  return places
}

function firstNotBefore(chains: readonly Chain[], y: number): number {
  let low = 0
  let high = chains.length
  while (low < high) {
    const middle = Math.floor((low + high) / 2)
    if (chains[middle].y < y) low = middle + 1
    else high = middle
  }
  return low
}

function longestInOrder(shared: readonly Shared[]): Shared[] {
  const chains: Chain[] = []
  for (const { x, y } of shared) {
    const place = firstNotBefore(chains, y)
    chains[place] = { x, y, previous: chains[place - 1] }
  }
  const inOrder: Shared[] = []
  for (let last = chains.at(-1); last !== undefined; last = last.previous) inOrder.push(last)
  return inOrder.reverse()
}

export function sharedLines(before: readonly string[], after: readonly string[]): Shared[] {
  const places = linesFoundOnce(after)
  const shared = [...linesFoundOnce(before)].flatMap(([line, x]) => {
    const y = places.get(line)
    return y === undefined ? [] : [{ x, y }]
  })
  return longestInOrder(shared)
}
