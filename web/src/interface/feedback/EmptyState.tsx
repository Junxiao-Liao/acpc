import type { LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { classNames } from '../classNames'
import { Icon } from '../Icon'
import { LONG_TEXT } from './longText'
import { titleText } from './titleText'

export function EmptyState({
  icon,
  title,
  text,
  action,
}: {
  icon?: LucideIcon
  title: string
  text?: ReactNode
  action?: ReactNode
}) {
  return (
    <div className="mx-auto flex max-w-sm flex-col items-center px-4 py-16 text-center">
      {icon !== undefined && (
        <span className="mb-4 flex size-11 items-center justify-center rounded-card bg-surface-hover text-text-secondary">
          <Icon icon={icon} size="medium" />
        </span>
      )}
      <h2 className={classNames(LONG_TEXT, 'w-full text-heading font-medium')}>
        {titleText(title)}
      </h2>
      {text !== undefined && <div className="mt-1.5 text-balance text-text-secondary">{text}</div>}
      {action !== undefined && <div className="mt-5">{action}</div>}
    </div>
  )
}
