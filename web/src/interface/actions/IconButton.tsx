import type { LucideIcon } from 'lucide-react'
import type { ComponentProps } from 'react'

import { classNames } from '../classNames'
import { Icon } from '../Icon'
import { Tooltip } from '../overlays/Tooltip'
import type { ButtonVariant } from './buttonStyles'

const VARIANTS: Record<ButtonVariant, string> = {
  primary: 'bg-accent text-on-accent enabled:hover:bg-accent-hover',
  secondary:
    'border border-border-strong bg-surface text-text-secondary enabled:hover:bg-surface-hover enabled:hover:text-text',
  ghost:
    'text-text-secondary enabled:hover:bg-surface-hover enabled:hover:text-text data-popup-open:bg-surface-hover data-popup-open:text-text aria-pressed:bg-surface-hover aria-pressed:text-text',
  danger: 'text-danger enabled:hover:bg-danger-soft',
}

const SIZES = {
  small: 'size-7 rounded-small touch:size-11',
  medium: 'size-9 rounded-control touch:size-11',
}

export function IconButton({
  icon,
  label,
  shortcut,
  variant = 'ghost',
  size = 'medium',
  round = false,
  className,
  ...rest
}: Omit<ComponentProps<'button'>, 'children' | 'aria-label'> & {
  icon: LucideIcon
  label: string
  shortcut?: string
  variant?: ButtonVariant
  size?: keyof typeof SIZES
  round?: boolean
}) {
  return (
    <Tooltip label={label} shortcut={shortcut}>
      <button
        type="button"
        {...rest}
        aria-label={label}
        className={classNames(
          'inline-flex shrink-0 items-center justify-center transition-colors disabled:opacity-40',
          VARIANTS[variant],
          SIZES[size],
          round && 'rounded-full',
          className,
        )}
      >
        <Icon icon={icon} size={size === 'small' ? 'small' : 'medium'} />
      </button>
    </Tooltip>
  )
}
