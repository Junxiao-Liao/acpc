import { type ReactNode, useState } from 'react'

import { PageHeader } from './PageHeader'

const WIDTHS = { reading: 'max-w-3xl', wide: 'max-w-5xl' }

export function Page({
  title,
  width = 'wide',
  menu,
  actions,
  children,
}: {
  title: string
  width?: keyof typeof WIDTHS
  menu?: ReactNode
  actions?: ReactNode
  children: ReactNode
}) {
  const [scrolled, setScrolled] = useState(false)
  return (
    <section aria-label={title} className="flex min-w-0 flex-1 flex-col">
      <PageHeader title={title} menu={menu} lined={scrolled}>
        {actions}
      </PageHeader>
      <div
        className="min-h-0 flex-1 overflow-y-auto"
        onScroll={(event) => setScrolled(event.currentTarget.scrollTop > 0)}
      >
        <div className={`mx-auto w-full px-4 pt-4 pb-16 md:px-8 md:pt-8 ${WIDTHS[width]}`}>
          {children}
        </div>
      </div>
    </section>
  )
}
