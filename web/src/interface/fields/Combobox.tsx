import { Combobox as BaseCombobox } from '@base-ui/react/combobox'
import { Check, ChevronDown } from 'lucide-react'

import { classNames } from '../classNames'
import { Icon } from '../Icon'
import { POPUP_LABEL, POPUP_MOTION, POPUP_ROW, POPUP_SURFACE } from '../overlays/popupStyles'
import { FIELD_CONTROL, FieldFrame } from './FieldFrame'
import type { SelectOption } from './Select'

export function Combobox({
  label,
  hideLabel,
  value,
  options,
  onChange,
  emptyText,
  placeholder,
  disabled = false,
}: {
  label: string
  hideLabel?: boolean
  value: string | null
  options: readonly SelectOption[]
  onChange: (value: string) => void
  emptyText: string
  placeholder?: string
  disabled?: boolean
}) {
  const selected = options.find((option) => option.value === value) ?? null
  return (
    <FieldFrame label={label} hideLabel={hideLabel}>
      <BaseCombobox.Root
        items={options}
        value={selected}
        disabled={disabled}
        onValueChange={(next) => next !== null && onChange(next.value)}
        isItemEqualToValue={(item, current) => item.value === current.value}
      >
        <BaseCombobox.InputGroup className="relative">
          <BaseCombobox.Input
            placeholder={placeholder}
            className={classNames(FIELD_CONTROL, 'h-9 pr-9 touch:h-11')}
          />
          <BaseCombobox.Trigger
            aria-label={label}
            className="absolute inset-y-0 right-0 flex w-9 items-center justify-center text-text-tertiary"
          >
            <Icon icon={ChevronDown} />
          </BaseCombobox.Trigger>
        </BaseCombobox.InputGroup>
        <BaseCombobox.Portal>
          <BaseCombobox.Positioner sideOffset={6} collisionPadding={8} className="z-50">
            <BaseCombobox.Popup
              className={classNames(
                POPUP_SURFACE,
                POPUP_MOTION,
                'max-h-[min(var(--available-height),22rem)] w-(--anchor-width) overflow-y-auto p-1.5',
              )}
            >
              <BaseCombobox.Empty>
                <span className={classNames(POPUP_LABEL, 'block')}>{emptyText}</span>
              </BaseCombobox.Empty>
              <BaseCombobox.List>
                {(option: SelectOption) => (
                  <BaseCombobox.Item key={option.value} value={option} className={POPUP_ROW}>
                    <span className="min-w-0 flex-1 truncate">{option.label}</span>
                    <BaseCombobox.ItemIndicator className="text-accent">
                      <Icon icon={Check} />
                    </BaseCombobox.ItemIndicator>
                  </BaseCombobox.Item>
                )}
              </BaseCombobox.List>
            </BaseCombobox.Popup>
          </BaseCombobox.Positioner>
        </BaseCombobox.Portal>
      </BaseCombobox.Root>
    </FieldFrame>
  )
}
