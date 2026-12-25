import { Select as BaseSelect } from '@base-ui/react/select'
import { Check, ChevronDown } from 'lucide-react'

import { classNames } from '../classNames'
import { Icon } from '../Icon'
import { POPUP_MOTION, POPUP_ROW, POPUP_SURFACE } from '../overlays/popupStyles'

export type SelectOption = { value: string; label: string; description?: string }

const VARIANTS = {
  field:
    'h-9 w-full rounded-control border border-border-strong bg-surface pr-2.5 pl-3 hover:border-text-tertiary touch:h-11',
  quiet:
    'h-8 rounded-full px-2.5 text-meta text-text-secondary hover:bg-surface-hover hover:text-text data-popup-open:bg-surface-hover touch:h-11',
}

export function Select({
  label,
  value,
  options,
  onChange,
  placeholder,
  disabled = false,
  variant = 'field',
}: {
  label: string
  value: string | null
  options: readonly SelectOption[]
  onChange: (value: string) => void
  placeholder?: string
  disabled?: boolean
  variant?: keyof typeof VARIANTS
}) {
  return (
    <BaseSelect.Root
      items={options}
      value={value}
      disabled={disabled}
      onValueChange={(next) => next !== null && onChange(next)}
    >
      <BaseSelect.Trigger
        aria-label={label}
        className={classNames(
          'flex min-w-0 select-none items-center gap-1.5 text-left transition-colors data-disabled:opacity-50',
          VARIANTS[variant],
        )}
      >
        <BaseSelect.Value
          placeholder={placeholder}
          className="min-w-0 flex-1 truncate data-placeholder:text-text-tertiary"
        />
        <BaseSelect.Icon className="text-text-tertiary">
          <Icon icon={ChevronDown} />
        </BaseSelect.Icon>
      </BaseSelect.Trigger>
      <BaseSelect.Portal>
        <BaseSelect.Positioner
          sideOffset={6}
          collisionPadding={8}
          alignItemWithTrigger={false}
          className="z-50"
        >
          <BaseSelect.Popup
            className={classNames(
              POPUP_SURFACE,
              POPUP_MOTION,
              'max-h-[min(var(--available-height),22rem)] min-w-(--anchor-width) max-w-96 overflow-y-auto p-1.5',
            )}
          >
            {options.map((option) => (
              <BaseSelect.Item key={option.value} value={option.value} className={POPUP_ROW}>
                <span className="min-w-0 flex-1">
                  <BaseSelect.ItemText className="block truncate">
                    {option.label}
                  </BaseSelect.ItemText>
                  {option.description !== undefined && (
                    <span className="block text-meta text-text-tertiary">{option.description}</span>
                  )}
                </span>
                <BaseSelect.ItemIndicator className="text-accent">
                  <Icon icon={Check} />
                </BaseSelect.ItemIndicator>
              </BaseSelect.Item>
            ))}
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  )
}
