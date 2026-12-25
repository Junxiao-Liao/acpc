import { LoaderCircle } from 'lucide-react'

import { classNames } from '../classNames'
import { Icon } from '../Icon'

export function Spinner({ label, className }: { label?: string; className?: string }) {
  return (
    <span
      role={label === undefined ? undefined : 'status'}
      className={classNames('inline-flex', className)}
    >
      <Icon icon={LoaderCircle} className="animate-spin" />
      {label !== undefined && <span className="sr-only">{label}</span>}
    </span>
  )
}
