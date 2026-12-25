import { ChevronRight, type LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { classNames } from '../../../interface/classNames'
import { Icon } from '../../../interface/Icon'

export function RowButton({
  icon,
  open,
  onToggle,
  failed = false,
  working = false,
  result,
  children,
}: {
  icon: LucideIcon
  open: boolean
  onToggle?: () => void
  failed?: boolean
  working?: boolean
  result?: ReactNode
  children: ReactNode
}) {
  const content = (
    <>
      <Icon icon={icon} className={failed ? 'text-danger' : 'text-text-tertiary'} />
      <span className={classNames('min-w-0 truncate', working && 'animate-shimmer')}>
        {children}
      </span>
      {onToggle !== undefined && (
        <Icon
          icon={ChevronRight}
          className={classNames(
            'size-3.5 text-text-tertiary transition-[rotate]',
            open && 'rotate-90',
          )}
        />
      )}
      {result !== undefined && (
        <span className="ml-auto flex shrink-0 items-center gap-2.5 pl-3 text-meta text-text-tertiary tabular-nums">
          {result}
        </span>
      )}
    </>
  )
  const style =
    'flex min-h-8 w-full items-center gap-2.5 text-left text-text-secondary touch:min-h-11'
  if (onToggle === undefined) return <div className={style}>{content}</div>
  return (
    <button
      type="button"
      aria-expanded={open}
      onClick={onToggle}
      className={classNames(
        style,
        'group/row -mx-2 w-[calc(100%+1rem)] rounded-control px-2 transition-colors hover:bg-surface-hover hover:text-text',
      )}
    >
      {content}
    </button>
  )
}
