import type { ReactNode } from 'react'

import { classNames } from '../classNames'
import { BUTTON_BASE, BUTTON_SIZES, BUTTON_VARIANTS, type ButtonVariant } from './buttonStyles'

export function LinkButton({
  href,
  variant = 'secondary',
  children,
}: {
  href: string
  variant?: ButtonVariant
  children: ReactNode
}) {
  return (
    <a
      href={href}
      className={classNames(BUTTON_BASE, BUTTON_VARIANTS[variant], BUTTON_SIZES.medium)}
    >
      {children}
    </a>
  )
}
