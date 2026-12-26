import { CircleAlert } from 'lucide-react'
import type { ReactNode } from 'react'

import { Icon } from '../Icon'
import { titleText } from './titleText'

export function ErrorNotice({
  title,
  detail,
  actions,
}: {
  title: string
  detail?: string
  actions?: ReactNode
}) {
  return (
    <div
      role="alert"
      className="flex gap-3 rounded-card border border-border bg-surface px-4 py-3 text-interface"
    >
      <Icon icon={CircleAlert} size="medium" className="mt-px text-danger" />
      <div className="min-w-0 flex-1">
        <p className="font-medium wrap-anywhere">{titleText(title)}</p>
        {detail !== undefined && (
          <p className="mt-0.5 text-text-secondary wrap-anywhere">{detail}</p>
        )}
        {actions !== undefined && <div className="mt-3 flex flex-wrap gap-2">{actions}</div>}
      </div>
    </div>
  )
}
