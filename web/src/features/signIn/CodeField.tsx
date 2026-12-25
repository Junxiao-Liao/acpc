import { useEffect, useId, useRef } from 'react'

import { classNames } from '../../interface/classNames'
import { STRINGS } from '../../strings'

const LENGTH = 6
const PLACES = Array.from({ length: LENGTH }, (_, index) => index)

export function CodeField({
  value,
  onChange,
  onComplete,
  disabled = false,
}: {
  value: string
  onChange: (value: string) => void
  onComplete: (value: string) => void
  disabled?: boolean
}) {
  const id = useId()
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => {
    if (!disabled) input.current?.focus()
  }, [disabled])
  const type = (text: string) => {
    const code = text.replace(/\D/g, '').slice(0, LENGTH)
    onChange(code)
    if (code.length === LENGTH && code !== value) onComplete(code)
  }
  return (
    <div>
      <label htmlFor={id} className="sr-only">
        {STRINGS.auth.verificationCode}
      </label>
      <div className="group relative grid grid-cols-6 gap-2">
        {PLACES.map((place) => (
          <span
            key={place}
            aria-hidden="true"
            className={classNames(
              'flex h-13 items-center justify-center rounded-control border border-border-strong bg-surface text-title font-medium tabular-nums transition-colors',
              disabled && 'opacity-50',
              place === Math.min(value.length, LENGTH - 1) &&
                'group-focus-within:border-accent group-focus-within:ring-1 group-focus-within:ring-accent',
            )}
          >
            {value[place]}
          </span>
        ))}
        <input
          ref={input}
          id={id}
          type="text"
          inputMode="numeric"
          autoComplete="one-time-code"
          required
          disabled={disabled}
          value={value}
          onChange={(event) => type(event.target.value)}
          className="absolute inset-0 size-full cursor-text text-[1rem] opacity-0"
        />
      </div>
    </div>
  )
}
