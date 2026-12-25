import type { ReactNode } from 'react'

import { classNames } from '../classNames'

const REACHABLE_BY_KEYBOARD = { tabIndex: 0 }

export function ScrollArea({
  label,
  className,
  children,
}: {
  label: string
  className?: string
  children: ReactNode
}) {
  return (
    <section
      {...REACHABLE_BY_KEYBOARD}
      aria-label={label}
      className={classNames('sideways-fade overflow-auto -outline-offset-2', className)}
    >
      {children}
    </section>
  )
}
