import type { LucideIcon } from 'lucide-react'

import { classNames } from './classNames'
import { Icon } from './Icon'

const SIZES = { small: 'size-7 text-note', large: 'size-10' }

export function RoundMark({
  mark,
  size = 'small',
}: {
  mark: string | LucideIcon
  size?: keyof typeof SIZES
}) {
  return (
    <span
      aria-hidden="true"
      className={classNames(
        'flex shrink-0 items-center justify-center rounded-full bg-accent-soft font-semibold text-accent',
        SIZES[size],
      )}
    >
      {typeof mark === 'string' ? mark : <Icon icon={mark} />}
    </span>
  )
}
