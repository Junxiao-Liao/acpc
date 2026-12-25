import { ChevronDown, type LucideIcon } from 'lucide-react'
import type { ComponentProps } from 'react'

import { classNames } from '../classNames'
import { Icon } from '../Icon'

export function PillButton({
  icon,
  opens = false,
  active = false,
  className,
  children,
  ...rest
}: ComponentProps<'button'> & { icon?: LucideIcon; opens?: boolean; active?: boolean }) {
  return (
    <button
      type="button"
      {...rest}
      className={classNames(
        'inline-flex h-8 min-w-0 select-none items-center gap-1.5 rounded-full px-2.5 text-meta transition-colors enabled:hover:bg-surface-hover enabled:hover:text-text disabled:opacity-50 data-popup-open:bg-surface-hover data-popup-open:text-text touch:h-11',
        active ? 'bg-accent-soft font-medium text-accent' : 'text-text-secondary',
        className,
      )}
    >
      {icon !== undefined && <Icon icon={icon} />}
      <span className="min-w-0 truncate">{children}</span>
      {opens && <Icon icon={ChevronDown} className="size-3.5 text-text-tertiary" />}
    </button>
  )
}
