import { CircleAlert } from 'lucide-react'
import type { ReactNode } from 'react'

import { classNames } from '../classNames'
import { Icon } from '../Icon'
import { LONG_TEXT } from './longText'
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
      className="flex gap-3 rounded-card border border-border border-l-3 border-l-danger bg-danger-soft px-4 py-3 text-interface"
    >
      <Icon icon={CircleAlert} size="medium" className="mt-px text-danger" />
      <div className="min-w-0 flex-1">
        <p className={classNames(LONG_TEXT, 'font-bold text-danger')}>{titleText(title)}</p>
        {detail !== undefined && (
          <p className={classNames(LONG_TEXT, 'mt-0.5 text-text-secondary')}>{detail}</p>
        )}
        {actions !== undefined && <div className="mt-3 flex flex-wrap gap-2">{actions}</div>}
      </div>
    </div>
  )
}
