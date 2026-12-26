import { ChevronRight, type LucideIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { classNames } from '../../../interface/classNames'
import { Icon } from '../../../interface/Icon'
import { RowText } from './RowText'

export function RowButton({
  icon,
  open,
  onToggle,
  hasDetail = true,
  wraps = false,
  failed = false,
  working = false,
  result,
  children,
}: {
  icon: LucideIcon
  open: boolean
  onToggle: () => void
  hasDetail?: boolean
  wraps?: boolean
  failed?: boolean
  working?: boolean
  result?: ReactNode
  children: ReactNode
}) {
  const [cut, setCut] = useState(false)
  const opens = hasDetail || (wraps && cut)
  const content = (
    <>
      <Icon icon={icon} className={failed ? 'text-danger' : 'text-text-tertiary'} />
      <RowText whole={open && wraps} working={working} onCutChange={setCut}>
        {children}
      </RowText>
      {opens && (
        <Icon
          icon={ChevronRight}
          className={classNames(
            'size-3.5 shrink-0 text-text-tertiary transition-[rotate]',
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
  const style = 'flex min-h-8 items-center gap-2.5 text-left text-text-secondary touch:min-h-11'
  if (!opens) return <div className={style}>{content}</div>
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
