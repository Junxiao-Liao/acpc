import type { ReactNode } from 'react'

export function SettingRow({
  title,
  detail,
  leading,
  children,
}: {
  title: ReactNode
  detail?: ReactNode
  leading?: ReactNode
  children?: ReactNode
}) {
  return (
    <div className="flex min-h-14 flex-wrap items-center gap-x-4 gap-y-2.5 px-4 py-3">
      {leading}
      <div className="min-w-0 flex-1 basis-24">
        <p className="font-medium wrap-anywhere">{title}</p>
        {detail !== undefined && (
          <div className="text-meta text-text-tertiary wrap-anywhere">{detail}</div>
        )}
      </div>
      {children}
    </div>
  )
}
