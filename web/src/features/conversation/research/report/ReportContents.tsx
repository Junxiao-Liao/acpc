import { type RefObject, useCallback, useEffect, useState } from 'react'

import { classNames } from '../../../../interface/classNames'
import type { ReportHeading } from './reportText'

const READING_LINE = 96

export function useReadHeading(
  area: RefObject<HTMLElement | null>,
  headings: readonly ReportHeading[],
): { current: string | undefined; follow: () => void } {
  const [current, setCurrent] = useState<string | undefined>(undefined)
  const follow = useCallback(() => {
    const top = area.current?.getBoundingClientRect().top ?? 0
    const passed = headings.findLast(({ id }) => {
      const heading = document.getElementById(id)
      return heading !== null && heading.getBoundingClientRect().top - top < READING_LINE
    })
    setCurrent(passed?.id)
  }, [area, headings])
  useEffect(follow, [follow])
  return { current, follow }
}

export function ReportContents({
  headings,
  current,
  onChoose,
}: {
  headings: readonly ReportHeading[]
  current: string | undefined
  onChoose: (id: string) => void
}) {
  const top = Math.min(...headings.map(({ level }) => level))
  return (
    <ol className="flex flex-col gap-px">
      {headings.map(({ id, text, level }) => (
        <li key={id}>
          <button
            type="button"
            aria-current={id === current ? 'true' : undefined}
            onClick={() => onChoose(id)}
            className={classNames(
              'w-full rounded-control px-3 py-1.5 text-left wrap-anywhere transition-colors hover:bg-surface-hover touch:min-h-11',
              level > top && 'pl-6',
              id === current ? 'bg-surface-hover font-medium' : 'text-text-secondary',
            )}
          >
            {text}
          </button>
        </li>
      ))}
    </ol>
  )
}
