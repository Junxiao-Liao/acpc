import { Switch as BaseSwitch } from '@base-ui/react/switch'
import { useId } from 'react'

export function Switch({
  label,
  detail,
  checked,
  onChange,
  disabled = false,
  hideLabel = false,
}: {
  label: string
  detail?: string
  checked: boolean
  onChange: (checked: boolean) => void
  disabled?: boolean
  hideLabel?: boolean
}) {
  const id = useId()
  return (
    <label htmlFor={id} className="flex min-h-9 items-center gap-4 touch:min-h-11">
      {!hideLabel && (
        <span className="min-w-0 flex-1">
          <span className="block font-medium">{label}</span>
          {detail !== undefined && (
            <span className="block text-meta text-text-tertiary">{detail}</span>
          )}
        </span>
      )}
      <BaseSwitch.Root
        id={id}
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onCheckedChange={onChange}
        className="flex h-5.5 w-9.5 shrink-0 rounded-full bg-text-tertiary p-0.5 transition-colors data-checked:bg-accent data-disabled:opacity-50"
      >
        <BaseSwitch.Thumb className="size-4.5 rounded-full bg-canvas transition-transform data-checked:translate-x-4" />
      </BaseSwitch.Root>
    </label>
  )
}
