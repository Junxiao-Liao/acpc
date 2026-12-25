import { Menu as MenuIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { classNames } from '../../interface/classNames'
import { STRINGS } from '../../strings'
import { useFrame } from './frameContext'
import { TitleMenu } from './TitleMenu'

export function PageHeader({
  title,
  detail,
  place,
  menu,
  lined = false,
  titleShown = true,
  children,
}: {
  title: string
  detail?: ReactNode
  place?: ReactNode
  menu?: ReactNode
  lined?: boolean
  titleShown?: boolean
  children?: ReactNode
}) {
  const { phone, openNavigation } = useFrame()
  const placeBelow = phone && place !== undefined
  return (
    <header
      className={classNames(
        'window-bar flex h-13 shrink-0 items-center gap-2 border-b transition-colors md:[--bar-padding:1rem]',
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
          className={
            titleShown
              ? classNames('max-w-full min-w-0 font-medium', menu !== undefined && 'md:-ml-2')
              : 'sr-only'
          }
        >
          {menu === undefined ? (
            <span className="block truncate px-1">{title}</span>
          ) : (
            <TitleMenu
              title={title}
              className={
                placeBelow
                  ? 'relative h-6 after:absolute after:inset-x-0 after:-top-2 after:-bottom-4'
                  : 'h-8 touch:h-11'
              }
            >
              {menu}
            </TitleMenu>
          )}
        </h1>
        {place !== undefined && (
          <div
            className={classNames(
              'flex',
              placeBelow ? 'max-w-full px-2' : 'min-w-0 max-w-1/2 shrink-[1000]',
            )}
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
