import { Checkbox as BaseCheckbox } from '@base-ui/react/checkbox'
import { Check } from 'lucide-react'

import { Icon } from '../Icon'

export function Checkbox({
  label,
  checked,
  onChange,
  disabled = false,
}: {
  label: string
  checked: boolean
  onChange: (checked: boolean) => void
  disabled?: boolean
}) {
  return (
    <label className="flex min-h-9 items-center gap-2.5 touch:min-h-11">
      <BaseCheckbox.Root
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onCheckedChange={onChange}
        className="flex size-4.5 shrink-0 items-center justify-center rounded-small border border-text-tertiary bg-surface text-on-accent transition-colors data-checked:border-accent data-checked:bg-accent data-disabled:opacity-50"
      >
        <BaseCheckbox.Indicator className="[&>svg]:size-3.5">
          <Icon icon={Check} />
        </BaseCheckbox.Indicator>
      </BaseCheckbox.Root>
      <span className="min-w-0">{label}</span>
    </label>
  )
}
