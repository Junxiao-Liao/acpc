import { type ReactNode, useEffect, useRef } from 'react'

import { classNames } from '../../../interface/classNames'

export function RowText({
  whole,
  working,
  onCutChange,
  children,
}: {
  whole: boolean
  working: boolean
  onCutChange: (cut: boolean) => void
  children: ReactNode
}) {
  const text = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    const element = text.current
    if (whole || element === null) return
    const observer = new ResizeObserver(() =>
      onCutChange(element.scrollWidth > element.clientWidth),
    )
    observer.observe(element)
    return () => observer.disconnect()
  }, [whole, onCutChange])
  return (
    <span
      ref={text}
      className={classNames(
        'min-w-0',
        whole ? 'py-1 wrap-anywhere' : 'truncate',
        working && 'animate-shimmer',
      )}
    >
      {children}
    </span>
  )
}
