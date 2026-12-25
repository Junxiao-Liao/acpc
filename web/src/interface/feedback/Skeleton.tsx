import { classNames } from '../classNames'

export function Skeleton({ className }: { className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={classNames(
        'block animate-shimmer rounded-small bg-surface-selected',
        className ?? 'h-4 w-full',
      )}
    />
  )
}
