import { classNames } from '../classNames'

const STATES = {
  working: 'animate-pulse-dot bg-accent',
  waiting: 'bg-waiting',
  unread: 'bg-accent',
  online: 'bg-success',
  offline: 'border border-text-tertiary',
  failed: 'bg-danger',
}

export type DotState = keyof typeof STATES

export function StatusDot({ state, label }: { state: DotState; label?: string }) {
  return (
    <span className="inline-flex shrink-0 items-center">
      <span aria-hidden="true" className={classNames('size-2 rounded-full', STATES[state])} />
      {label !== undefined && <span className="sr-only">{label}</span>}
    </span>
  )
}
