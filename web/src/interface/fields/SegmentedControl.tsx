import { Radio } from '@base-ui/react/radio'
import { RadioGroup } from '@base-ui/react/radio-group'
import type { LucideIcon } from 'lucide-react'

import { Icon } from '../Icon'

export function SegmentedControl<Value extends string>({
  label,
  value,
  options,
  onChange,
  disabled = false,
}: {
  label: string
  value: Value | null
  options: ReadonlyArray<{ value: Value; label: string; icon?: LucideIcon }>
  onChange: (value: Value) => void
  disabled?: boolean
}) {
  return (
    <RadioGroup
      aria-label={label}
      value={value}
      disabled={disabled}
      onValueChange={(next) => next !== null && onChange(next as Value)}
      className="flex w-full rounded-control bg-surface-hover p-0.5"
    >
      {options.map((option) => (
        <Radio.Root
          key={option.value}
          value={option.value}
          aria-label={option.label}
          className="flex h-8 min-w-0 flex-1 cursor-pointer select-none items-center justify-center gap-1.5 rounded-[0.5rem] px-2.5 text-meta font-medium text-text-secondary transition-colors hover:text-text data-checked:bg-surface-raised data-checked:text-text data-checked:shadow-composer data-disabled:cursor-default data-disabled:opacity-50 touch:h-10"
        >
          {option.icon !== undefined && <Icon icon={option.icon} />}
          <span className="truncate">{option.label}</span>
        </Radio.Root>
      ))}
    </RadioGroup>
  )
}
