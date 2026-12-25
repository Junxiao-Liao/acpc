import type { ReactNode } from 'react'

export function SettingBox({
  title,
  trailing,
  children,
}: {
  title: string
  trailing?: ReactNode
  children?: ReactNode
}) {
  return (
    <section aria-label={title} className="px-4 pt-2 pb-4">
      <header className="flex min-h-9 items-center justify-between gap-2">
        <h2 className="font-medium">{title}</h2>
        {trailing}
      </header>
      {children}
    </section>
  )
}
