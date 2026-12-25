import { useCallback, useRef, useState } from 'react'

import type { ReportHeading } from './reportText'

const READING_LINE = 96
const READER_SCROLLS = ['wheel', 'touchmove', 'pointerdown', 'keydown'] as const

const isAtEnd = ({ scrollTop, scrollHeight, clientHeight }: HTMLElement): boolean =>
  scrollTop > 0 && scrollHeight - clientHeight - scrollTop < 2

function headingRead(area: HTMLElement, headings: readonly ReportHeading[]) {
  if (isAtEnd(area)) return headings.at(-1)
  const { top } = area.getBoundingClientRect()
  return headings.findLast(({ id }) => {
    const heading = document.getElementById(id)
    return heading !== null && heading.getBoundingClientRect().top - top < READING_LINE
  })
}

export function useReadHeading(headings: readonly ReportHeading[]) {
  const area = useRef<HTMLDivElement>(null)
  const [current, setCurrent] = useState<string | undefined>(undefined)
  const chosen = useRef(false)
  const attach = useCallback((element: HTMLDivElement) => {
    area.current = element
    const release = () => {
      chosen.current = false
    }
    for (const kind of READER_SCROLLS) element.addEventListener(kind, release, { passive: true })
    return () => {
      for (const kind of READER_SCROLLS) element.removeEventListener(kind, release)
      area.current = null
    }
  }, [])
  const follow = useCallback(() => {
    if (area.current !== null && !chosen.current)
      setCurrent(headingRead(area.current, headings)?.id)
  }, [headings])
  const choose = useCallback((id: string) => {
    chosen.current = true
    setCurrent(id)
  }, [])
  return { area, attach, current, follow, choose }
}
