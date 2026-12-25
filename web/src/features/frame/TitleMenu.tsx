import { ChevronDown } from 'lucide-react'
import type { ReactNode } from 'react'

import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'
import { Menu } from '../../interface/overlays/Menu'

export function TitleMenu({
  title,
  className,
  children,
}: {
  title: string
  className: string
  children: ReactNode
}) {
  return (
    <Menu
      trigger={
        <button
          type="button"
          className={classNames(
            'flex max-w-full items-center gap-1 rounded-control px-2 transition-colors hover:bg-surface-hover data-popup-open:bg-surface-hover',
            className,
          )}
        >
          <span className="truncate">{title}</span>
          <Icon icon={ChevronDown} className="text-text-tertiary" />
        </button>
      }
    >
      {children}
    </Menu>
  )
}
