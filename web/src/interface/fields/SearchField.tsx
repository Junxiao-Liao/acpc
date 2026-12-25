import { Search } from 'lucide-react'
import type { ComponentProps, ReactNode } from 'react'

import { Icon } from '../Icon'

export function SearchField({
  label,
  value,
  onChange,
  trailing,
  ...rest
}: Omit<ComponentProps<'input'>, 'value' | 'onChange' | 'type' | 'style' | 'className'> & {
  label: string
  value: string
  onChange: (value: string) => void
  trailing?: ReactNode
}) {
  return (
    <label className="flex h-10 w-full items-center gap-2.5 rounded-control border border-border-strong bg-surface px-3 transition-colors focus-within:border-accent hover:border-text-tertiary hover:focus-within:border-accent touch:h-11">
      <Icon icon={Search} className="text-text-tertiary" />
      <input
        {...rest}
        type="search"
        aria-label={label}
        placeholder={label}
        value={value}
        onChange={(event) => onChange(event.currentTarget.value)}
        className="min-w-0 flex-1 bg-transparent outline-none touch:text-[1rem]"
      />
      {trailing}
    </label>
  )
}
