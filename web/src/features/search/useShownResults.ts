import { useCallback, useState } from 'react'

const RESULTS_AT_ONCE = 200
const AHEAD = '600px'

export function useShownResults(query: string) {
  const [reached, setReached] = useState({ query, shown: RESULTS_AT_ONCE })
  const shown = reached.query === query ? reached.shown : RESULTS_AT_ONCE
  const end = useCallback(
    (element: HTMLElement | null) => {
      if (element === null) return
      const observer = new IntersectionObserver(
        ([entry]) => {
          if (entry.isIntersecting) setReached({ query, shown: shown + RESULTS_AT_ONCE })
        },
        { root: element.parentElement, rootMargin: AHEAD },
      )
      observer.observe(element)
      return () => observer.disconnect()
    },
    [query, shown],
  )
  return { shown, end }
}
