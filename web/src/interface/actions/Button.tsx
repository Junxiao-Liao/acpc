import type { LucideIcon } from 'lucide-react'
import type { ComponentProps } from 'react'

import { classNames } from '../classNames'
import { Spinner } from '../feedback/Spinner'
import { Icon } from '../Icon'
import { BUTTON_BASE, BUTTON_SIZES, BUTTON_VARIANTS, type ButtonVariant } from './buttonStyles'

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
  size?: keyof typeof BUTTON_SIZES
  icon?: LucideIcon
  working?: boolean
}) {
  return (
    <button
      type="button"
      {...rest}
      disabled={disabled === true || working}
      className={classNames(BUTTON_BASE, BUTTON_VARIANTS[variant], BUTTON_SIZES[size], className)}
    >
      {working ? <Spinner /> : icon !== undefined && <Icon icon={icon} />}
      {children}
    </button>
  )
}
