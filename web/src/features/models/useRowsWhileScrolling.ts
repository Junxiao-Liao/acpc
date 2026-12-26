import { useCallback, useState } from 'react'

import type { ModelGroup } from './modelChoices'

const ROWS_AT_ONCE = 200
const AHEAD = '600px'

function firstRows(groups: readonly ModelGroup[], count: number): readonly ModelGroup[] {
  let left = count
  return groups.flatMap(({ harness, items }) => {
    const shown = items.slice(0, left)
    left -= shown.length
    return shown.length === 0 ? [] : [{ harness, items: shown }]
  })
}

export function useRowsWhileScrolling(
  groups: readonly ModelGroup[],
  query: string,
  isCurrent: (choice: ModelGroup['items'][number]) => boolean,
) {
  const [scrolled, setScrolled] = useState({ query, count: ROWS_AT_ONCE })
  const all = groups.flatMap(({ items }) => items)
  const reached = scrolled.query === query ? scrolled.count : ROWS_AT_ONCE
  const count = Math.max(reached, all.findIndex(isCurrent) + ROWS_AT_ONCE)
  const whole = all.length <= count

  const end = useCallback(
    (element: HTMLElement | null) => {
      if (element === null) return
      const observer = new IntersectionObserver(
        ([entry]) => {
          if (entry.isIntersecting) setScrolled({ query, count: count + ROWS_AT_ONCE })
        },
        { root: element.parentElement, rootMargin: AHEAD },
      )
      observer.observe(element)
      return () => observer.disconnect()
    },
    [query, count],
  )

  return { rows: whole ? groups : firstRows(groups, count), end: whole ? undefined : end }
}
