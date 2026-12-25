import type { ReactNode } from 'react'

import { classNames } from '../classNames'

type ListRowProps = {
  title: string
  detail?: ReactNode
  hint?: string
  leading?: ReactNode
  trailing?: ReactNode
  actions?: ReactNode
  className?: string
} & (
  | { href: string; current?: boolean; onSelect?: () => void }
  | { href?: undefined; current?: undefined; onSelect: () => void }
)

const TARGET = 'min-w-0 flex-1 truncate text-left outline-none after:absolute after:inset-0'

export function ListRow({
  title,
  detail,
  hint,
  leading,
  trailing,
  actions,
  className,
  href,
  current,
  onSelect,
}: ListRowProps) {
  return (
    <div
      className={classNames(
        'group relative flex items-center gap-3 rounded-control transition-colors has-[[data-row]:focus-visible]:outline-2 has-[[data-row]:focus-visible]:outline-accent hover:bg-surface-hover',
        current === true && 'bg-surface-selected hover:bg-surface-selected',
        className ?? 'min-h-9 px-2.5 py-1.5 touch:min-h-11',
      )}
    >
      {leading}
      <div className="flex min-w-0 flex-1 flex-col">
        {href === undefined ? (
          <button type="button" data-row title={hint} onClick={onSelect} className={TARGET}>
            {title}
          </button>
        ) : (
          <a
            href={href}
            data-row
            title={hint}
            aria-current={current === true ? 'page' : undefined}
            onClick={onSelect}
            className={TARGET}
          >
            {title}
          </a>
        )}
        {detail !== undefined && (
          <span className="truncate text-meta text-text-tertiary">{detail}</span>
        )}
      </div>
      {trailing}
      {actions !== undefined && <div className="relative z-1 flex items-center">{actions}</div>}
    </div>
  )
}
