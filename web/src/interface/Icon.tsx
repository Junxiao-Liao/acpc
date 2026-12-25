import type { LucideIcon } from 'lucide-react'

import { classNames } from './classNames'

export function Icon({
  icon: Shape,
  size = 'small',
  className,
}: {
  icon: LucideIcon
  size?: 'small' | 'medium'
  className?: string
}) {
  const pixels = size === 'small' ? 16 : 18
  return (
    <Shape
      width={pixels}
      height={pixels}
      strokeWidth={1.75}
      aria-hidden="true"
      focusable="false"
      className={classNames('shrink-0', className)}
    />
  )
}
