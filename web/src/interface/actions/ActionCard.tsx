import type { LucideIcon } from 'lucide-react'
import type { ComponentProps } from 'react'

import { Spinner } from '../feedback/Spinner'
import { Icon } from '../Icon'

export function ActionCard({
  icon,
  working = false,
  children,
  ...rest
}: Omit<ComponentProps<'button'>, 'className'> & { icon: LucideIcon; working?: boolean }) {
  return (
    <button
      type="button"
      {...rest}
      className="flex flex-col items-start gap-4 rounded-card border border-border bg-surface p-4 text-left font-medium transition-colors enabled:hover:border-border-strong enabled:hover:bg-surface-hover"
    >
      <span className="flex size-9 items-center justify-center rounded-control bg-accent-soft text-accent">
        {working ? <Spinner /> : <Icon icon={icon} size="medium" />}
      </span>
      {children}
    </button>
  )
}
