import type { ReactNode } from 'react'

export function SettingRow({
  title,
  detail,
  children,
}: {
  title: string
  detail?: string
  children?: ReactNode
}) {
  return (
    <div className="flex min-h-13 items-center gap-6 border-b border-border py-3 last:border-0">
      <div className="min-w-0 flex-1">
        <p className="font-medium wrap-anywhere">{title}</p>
        {detail !== undefined && <p className="text-text-secondary">{detail}</p>}
      </div>
      {children}
    </div>
  )
}
