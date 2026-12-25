import type { ReactNode } from 'react'

import { classNames } from '../classNames'
import { BUTTON_BASE, BUTTON_SIZES, BUTTON_VARIANTS, type ButtonVariant } from './buttonStyles'

export function LinkButton({
  href,
  variant = 'secondary',
  outside = false,
  children,
}: {
  href: string
  variant?: ButtonVariant
  outside?: boolean
  children: ReactNode
}) {
  return (
    <a
      href={href}
      target={outside ? '_blank' : undefined}
      rel={outside ? 'noopener noreferrer' : undefined}
      className={classNames(BUTTON_BASE, BUTTON_VARIANTS[variant], BUTTON_SIZES.medium)}
    >
      {children}
    </a>
  )
}
