import { Meter as BaseMeter } from '@base-ui/react/meter'

import { classNames } from '../classNames'

const NEARLY_FULL = 0.9

export function Meter({
  label,
  text,
  used,
  total,
}: {
  label: string
  text: string
  used: number
  total: number
}) {
  const share = total === 0 ? 0 : Math.min(1, used / total)
  return (
    <BaseMeter.Root
      aria-label={label}
      aria-valuetext={text}
      value={share * 100}
      className="w-full basis-full"
    >
      <BaseMeter.Track className="h-1.5 overflow-hidden rounded-full bg-surface-hover">
        <BaseMeter.Indicator
          className={classNames('rounded-full', share >= NEARLY_FULL ? 'bg-danger' : 'bg-accent')}
        />
      </BaseMeter.Track>
    </BaseMeter.Root>
  )
}
