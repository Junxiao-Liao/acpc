import { useId } from 'react'

import { classNames } from '../../interface/classNames'
import { STRINGS } from '../../strings'

const LENGTH = 6
const PLACES = Array.from({ length: LENGTH }, (_, index) => index)

export function CodeField({
  value,
  onChange,
}: {
  value: string
  onChange: (value: string) => void
}) {
  const id = useId()
  return (
    <div>
      <label htmlFor={id} className="mb-1.5 block font-medium">
        {STRINGS.auth.verificationCode}
      </label>
      <div className="group relative grid grid-cols-6 gap-2">
        {PLACES.map((place) => (
          <span
            key={place}
            aria-hidden="true"
            className={classNames(
              'flex h-13 items-center justify-center rounded-control border border-border-strong bg-surface text-title font-medium tabular-nums transition-colors',
              place === Math.min(value.length, LENGTH - 1) &&
                'group-focus-within:border-accent group-focus-within:ring-1 group-focus-within:ring-accent',
            )}
          >
            {value[place]}
          </span>
        ))}
        <input
          id={id}
          type="text"
          inputMode="numeric"
          autoComplete="one-time-code"
          maxLength={LENGTH}
          required
          value={value}
          onChange={(event) => onChange(event.target.value.replace(/\D/g, ''))}
          ref={(element) => element?.focus()}
          className="absolute inset-0 size-full cursor-text text-[1rem] opacity-0"
        />
      </div>
    </div>
  )
}
