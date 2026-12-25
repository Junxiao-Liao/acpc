import { ArrowLeft, Menu as MenuIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'
import { useFrame } from './frameContext'
import { TitleMenu } from './TitleMenu'

const WIDTHS = { reading: 'max-w-3xl', wide: 'max-w-5xl' }
const TITLE_LEAVES_AT = 44

type Back = { label: string; address: string }

function PageBar({ title, scrolled, back }: { title: string; scrolled: boolean; back?: Back }) {
  const { phone, openNavigation } = useFrame()
  return (
    <div
      className={classNames(
        'window-bar flex h-13 shrink-0 items-center gap-2 border-b transition-colors md:[--bar-padding:1.5rem]',
        scrolled ? 'border-border' : 'border-transparent',
      )}
    >
      {phone && back !== undefined && (
        <a
          href={back.address}
          aria-label={back.label}
          className="flex size-11 items-center justify-center rounded-control text-text-secondary hover:bg-surface-hover"
        >
          <Icon icon={ArrowLeft} size="medium" />
        </a>
      )}
      {phone && back === undefined && (
        <IconButton icon={MenuIcon} label={STRINGS.frame.openNavigation} onClick={openNavigation} />
      )}
      <span
        aria-hidden="true"
        className={classNames(
          'min-w-0 truncate px-1 font-medium transition-opacity',
          !scrolled && 'opacity-0',
        )}
      >
        {title}
      </span>
    </div>
  )
}

export function Page({
  title,
  width = 'wide',
  back,
  menu,
  actions,
  children,
}: {
  title: string
  width?: keyof typeof WIDTHS
  back?: Back
  menu?: ReactNode
  actions?: ReactNode
  children: ReactNode
}) {
  const [scrolled, setScrolled] = useState(false)
  const { phone } = useFrame()
  return (
    <section aria-label={title} className="window-column flex min-w-0 flex-1 flex-col">
      <PageBar title={title} scrolled={scrolled} back={back} />
      <div
        className="min-h-0 flex-1 overflow-y-auto"
        onScroll={(event) => setScrolled(event.currentTarget.scrollTop > TITLE_LEAVES_AT)}
      >
        <div
          className={classNames(
            '@container mx-auto w-full px-4 pt-1 pb-16 md:px-8 md:pt-3',
            WIDTHS[width],
            title === '' && 'flex min-h-full flex-col justify-center',
          )}
        >
          {back !== undefined && !phone && (
            <a
              href={back.address}
              className="mb-1.5 -ml-1 inline-flex items-center gap-1.5 rounded-control px-1 text-text-secondary transition-colors hover:text-text"
            >
              <Icon icon={ArrowLeft} className="size-3.5" />
              {back.label}
            </a>
          )}
          {title !== '' && (
            <header className="mb-5 flex min-h-9 items-center gap-3 md:mb-7">
              <h1 className="min-w-0 flex-1 text-title font-semibold tracking-tight">
                {menu === undefined ? (
                  <span className="block truncate">{title}</span>
                ) : (
                  <TitleMenu title={title} className="-ml-2 h-9 touch:h-11">
                    {menu}
                  </TitleMenu>
                )}
              </h1>
              {actions}
            </header>
          )}
          {children}
        </div>
      </div>
    </section>
  )
}
