import { ChevronDown, Menu as MenuIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'
import { Menu } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import { useFrame } from './frameContext'

export function PageHeader({
  title,
  detail,
  menu,
  lined = false,
  children,
}: {
  title: string
  detail?: ReactNode
  menu?: ReactNode
  lined?: boolean
  children?: ReactNode
}) {
  const { phone, openNavigation } = useFrame()
  return (
    <header
      className={classNames(
        'flex h-13 shrink-0 items-center gap-2 border-b px-2 transition-colors md:px-4',
        lined ? 'border-border' : 'border-transparent',
      )}
    >
      {phone && (
        <IconButton icon={MenuIcon} label={STRINGS.frame.openNavigation} onClick={openNavigation} />
      )}
      <div className="flex min-w-0 flex-1 items-center gap-2">
        <h1 className={classNames('min-w-0 font-medium', menu !== undefined && 'md:-ml-2')}>
          {menu === undefined ? (
            <span className="block truncate px-1">{title}</span>
          ) : (
            <Menu
              trigger={
                <button
                  type="button"
                  className="flex h-8 max-w-full items-center gap-1 rounded-control px-2 transition-colors hover:bg-surface-hover data-popup-open:bg-surface-hover touch:h-11"
                >
                  <span className="truncate">{title}</span>
                  <Icon icon={ChevronDown} className="text-text-tertiary" />
                </button>
              }
            >
              {menu}
            </Menu>
          )}
        </h1>
        {detail}
      </div>
      {children !== undefined && <div className="flex shrink-0 items-center gap-1">{children}</div>}
    </header>
  )
}
