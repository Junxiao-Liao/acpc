import type { LucideIcon } from 'lucide-react'
import type { ComponentProps } from 'react'

import { classNames } from '../classNames'
import { Spinner } from '../feedback/Spinner'
import { Icon } from '../Icon'

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger'

const VARIANTS: Record<ButtonVariant, string> = {
  primary: 'bg-accent text-on-accent enabled:hover:bg-accent-hover',
  secondary: 'border border-border-strong bg-surface text-text enabled:hover:bg-surface-hover',
  ghost: 'text-text-secondary enabled:hover:bg-surface-hover enabled:hover:text-text',
  danger: 'bg-danger text-on-danger enabled:hover:opacity-90',
}

const SIZES = {
  small: 'h-8 gap-1.5 px-2.5 text-meta touch:h-11 touch:px-3.5',
  medium: 'h-9 gap-2 px-3.5 text-interface touch:h-11',
}

export function Button({
  variant = 'secondary',
  size = 'medium',
  icon,
  working = false,
  className,
  children,
  disabled,
  ...rest
}: ComponentProps<'button'> & {
  variant?: ButtonVariant
  size?: keyof typeof SIZES
  icon?: LucideIcon
  working?: boolean
}) {
  return (
    <button
      type="button"
      {...rest}
      disabled={disabled === true || working}
      className={classNames(
        'inline-flex shrink-0 select-none items-center justify-center whitespace-nowrap rounded-control font-medium transition-colors disabled:opacity-50',
        VARIANTS[variant],
        SIZES[size],
        className,
      )}
    >
      {working ? <Spinner /> : icon !== undefined && <Icon icon={icon} />}
      {children}
    </button>
  )
}
