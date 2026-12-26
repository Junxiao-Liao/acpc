import type { ListItem } from '../types'

export type LoadedPart = { newest: ListItem | null; oldest: ListItem | null; more: boolean }

export const NOTHING_LOADED: LoadedPart = { newest: null, oldest: null, more: true }

export const PAGE_LENGTH = 50

const newestFirst = (left: ListItem, right: ListItem): number =>
  right.created_at_ms - left.created_at_ms || right.id.localeCompare(left.id)

export function withPage<T extends ListItem>(current: readonly T[] | null, page: readonly T[]) {
  const merged = new Map([...(current ?? []), ...page].map((item) => [item.id, item]))
  return [...merged.values()].sort(newestFirst)
}

export function afterNewestPage(part: LoadedPart, page: readonly ListItem[]): LoadedPart {
  const [newest = null] = page
  const oldest = page.at(-1) ?? null
  const more = page.length === PAGE_LENGTH
  const joined =
    more && part.newest !== null && oldest !== null && newestFirst(part.newest, oldest) <= 0
  return joined ? { ...part, newest } : { newest, oldest, more }
}

export function afterOlderPage(
  part: LoadedPart,
  before: ListItem | null,
  page: readonly ListItem[],
): LoadedPart {
  if (part.oldest?.id !== before?.id) return part
  return {
    newest: part.newest ?? page[0] ?? null,
    oldest: page.at(-1) ?? before,
    more: page.length === PAGE_LENGTH,
  }
}
