import type { Citation, Passage, Research } from './researchTypes'

export type SourcePassage = { passage: Passage; citations: readonly Citation[] }

export type Source = {
  address: string
  number?: number
  url: string
  title: string
  site: string
  opened: boolean
  passages: readonly SourcePassage[]
}

export const pageAddress = (url: string): string => (url.split('#')[0] ?? url).replace(/\/+$/, '')

export function siteOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, '')
  } catch {
    return url
  }
}

export function pathOf(url: string): string {
  try {
    const { pathname, search } = new URL(url)
    const path = decodeURI(`${pathname}${search}`)
    return `${siteOf(url)}${path === '/' ? '' : path}`
  } catch {
    return url
  }
}

function groupedBy<Item>(items: readonly Item[], keyOf: (item: Item) => string) {
  const groups = new Map<string, Item[]>()
  for (const item of items) groups.set(keyOf(item), [...(groups.get(keyOf(item)) ?? []), item])
  return groups
}

export function sourcesOf({ passages, report }: Pick<Research, 'passages' | 'report'>): Source[] {
  const citations = report?.citations ?? []
  const byPassage = groupedBy(citations, ({ passage }) => passage)
  return [...groupedBy(passages, ({ url }) => pageAddress(url))]
    .map(([address, saved]) => {
      const cited = saved.find(({ id }) => byPassage.has(id))
      const { url, title } = cited ?? saved[0]
      return {
        address,
        number: byPassage.get(cited?.id ?? '')?.[0]?.source,
        url,
        title,
        site: siteOf(url),
        opened: saved.some(({ opened }) => opened),
        passages: saved.map((passage) => ({
          passage,
          citations: byPassage.get(passage.id) ?? [],
        })),
      }
    })
    .sort((a, b) => (a.number ?? Infinity) - (b.number ?? Infinity))
}

export const isCited = ({ number }: Source): boolean => number !== undefined

export function sourceCount(research: Research): number {
  const sources = sourcesOf(research)
  return research.report === undefined ? sources.length : sources.filter(isCited).length
}

export function citationCounts(citations: readonly Citation[]) {
  const count = (state: Citation['state']) =>
    citations.filter((citation) => citation.state === state).length
  return { notChecked: count('not_checked'), notSupported: count('not_supported') }
}
