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
  place,
  menu,
  lined = false,
  children,
}: {
  title: string
  detail?: ReactNode
  place?: ReactNode
  menu?: ReactNode
  lined?: boolean
  children?: ReactNode
}) {
  const { phone, openNavigation } = useFrame()
  const placeBelow = phone && place !== undefined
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
      <div
        className={classNames(
          'flex min-w-0 flex-1',
          placeBelow ? 'flex-col items-start' : 'items-center gap-2',
        )}
      >
        <h1
          className={classNames('max-w-full min-w-0 font-medium', menu !== undefined && 'md:-ml-2')}
        >
          {menu === undefined ? (
            <span className="block truncate px-1">{title}</span>
          ) : (
            <Menu
              trigger={
                <button
                  type="button"
                  className={classNames(
                    'flex max-w-full items-center gap-1 rounded-control px-2 transition-colors hover:bg-surface-hover data-popup-open:bg-surface-hover',
                    placeBelow
                      ? 'relative h-6 after:absolute after:inset-x-0 after:-top-2 after:-bottom-4'
                      : 'h-8 touch:h-11',
                  )}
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
        {place !== undefined && (
          <div
            className={classNames('flex', placeBelow ? 'max-w-full px-2' : 'max-w-1/2 shrink-0')}
          >
            {place}
          </div>
        )}
        {detail}
      </div>
      {children !== undefined && <div className="flex shrink-0 items-center gap-1">{children}</div>}
    </header>
  )
}
