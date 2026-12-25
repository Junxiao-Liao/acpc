import type { ReactNode } from 'react'

export function SettingGroup({
  title,
  trailing,
  children,
}: {
  title?: string
  trailing?: ReactNode
  children: ReactNode
}) {
  return (
    <section aria-label={title} className="mt-7 first:mt-0">
      {title !== undefined && (
        <header className="mb-2 flex items-center justify-between gap-3 px-1">
          <h3 className="font-medium">{title}</h3>
          {trailing}
        </header>
      )}
      <div className="divide-y divide-border rounded-card border border-border bg-surface">
        {children}
      </div>
    </section>
  )
}
