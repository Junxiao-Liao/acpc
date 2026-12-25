import { Combobox as BaseCombobox } from '@base-ui/react/combobox'
import { Check, ChevronDown, Search } from 'lucide-react'

import { classNames } from '../classNames'
import { Icon } from '../Icon'
import {
  POPUP_LABEL,
  POPUP_MOTION,
  POPUP_ROW,
  POPUP_SEARCH,
  POPUP_SEARCH_INPUT,
  POPUP_SURFACE,
} from '../overlays/popupStyles'
import type { SelectOption } from './Select'
import { SELECT_TRIGGER, SELECT_VALUE, SELECT_VARIANTS } from './selectStyles'

export function Combobox({
  label,
  value,
  options,
  onChange,
  searchText,
  emptyText,
  placeholder,
  disabled = false,
}: {
  label: string
  value: string | null
  options: readonly SelectOption[]
  onChange: (value: string) => void
  searchText: string
  emptyText: string
  placeholder?: string
  disabled?: boolean
}) {
  return (
    <BaseCombobox.Root
      items={options}
      value={options.find((option) => option.value === value) ?? null}
      disabled={disabled}
      onValueChange={(next) => next !== null && onChange(next.value)}
      isItemEqualToValue={(item, current) => item.value === current.value}
    >
      <BaseCombobox.Trigger
        aria-label={label}
        className={classNames(SELECT_TRIGGER, SELECT_VARIANTS.field)}
      >
        <span className={SELECT_VALUE}>
          <BaseCombobox.Value placeholder={placeholder} />
        </span>
        <BaseCombobox.Icon className="text-text-tertiary">
          <Icon icon={ChevronDown} />
        </BaseCombobox.Icon>
      </BaseCombobox.Trigger>
      <BaseCombobox.Portal>
        <BaseCombobox.Positioner sideOffset={6} collisionPadding={8} className="z-50">
          <BaseCombobox.Popup
            aria-label={label}
            className={classNames(
              POPUP_SURFACE,
              POPUP_MOTION,
              'flex max-h-[min(var(--available-height),22rem)] w-max max-w-[min(24rem,var(--available-width))] min-w-(--anchor-width) flex-col',
            )}
          >
            <div className={POPUP_SEARCH}>
              <Icon icon={Search} />
              <BaseCombobox.Input
                aria-label={searchText}
                placeholder={searchText}
                className={POPUP_SEARCH_INPUT}
              />
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-1.5">
              <BaseCombobox.Empty>
                <span className={classNames(POPUP_LABEL, 'block')}>{emptyText}</span>
              </BaseCombobox.Empty>
              <BaseCombobox.List aria-label={label}>
                {(option: SelectOption) => (
                  <BaseCombobox.Item key={option.value} value={option} className={POPUP_ROW}>
                    <span className="min-w-0 flex-1 truncate">{option.label}</span>
                    <BaseCombobox.ItemIndicator className="text-accent">
                      <Icon icon={Check} />
                    </BaseCombobox.ItemIndicator>
                  </BaseCombobox.Item>
                )}
              </BaseCombobox.List>
            </div>
          </BaseCombobox.Popup>
        </BaseCombobox.Positioner>
      </BaseCombobox.Portal>
    </BaseCombobox.Root>
  )
}
