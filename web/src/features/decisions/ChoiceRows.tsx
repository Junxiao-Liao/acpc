import { Checkbox } from '@base-ui/react/checkbox'
import { CheckboxGroup } from '@base-ui/react/checkbox-group'
import { Radio } from '@base-ui/react/radio'
import { RadioGroup } from '@base-ui/react/radio-group'
import { Check } from 'lucide-react'
import type { ReactNode } from 'react'

import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'

export type ChoiceRow = { value: string; label: string; description?: string }

const ROWS = 'flex flex-col gap-1.5'

const ROW =
  'group/choice flex min-h-11 w-full cursor-pointer select-none items-start gap-3 rounded-card border border-border px-3.5 py-2.5 text-left transition-colors hover:bg-surface-hover data-checked:border-accent data-checked:bg-accent-soft data-disabled:cursor-default data-disabled:opacity-60'

const MARK =
  'mt-0.5 flex size-4.5 shrink-0 items-center justify-center border border-text-tertiary text-on-accent transition-colors group-data-checked/choice:border-accent group-data-checked/choice:bg-accent'

function RowContent({ row, mark }: { row: ChoiceRow; mark: ReactNode }) {
  return (
    <>
      {mark}
      <span className="min-w-0 flex-1 wrap-anywhere">
        <span className="font-medium">{row.label}</span>
        {row.description !== undefined && (
          <span className="block text-meta text-text-secondary">{row.description}</span>
        )}
      </span>
    </>
  )
}

const ROUND_MARK = (
  <span aria-hidden="true" className={classNames(MARK, 'rounded-full')}>
    <span className="size-1.5 rounded-full bg-on-accent opacity-0 group-data-checked/choice:opacity-100" />
  </span>
)

const CHECK_MARK = (
  <span aria-hidden="true" className={classNames(MARK, 'rounded-small')}>
    <Icon icon={Check} className="size-3.5 opacity-0 group-data-checked/choice:opacity-100" />
  </span>
)

export function ChoiceRows({
  label,
  rows,
  several,
  chosen,
  disabled,
  onChange,
}: {
  label: string
  rows: readonly ChoiceRow[]
  several: boolean
  chosen: readonly string[]
  disabled: boolean
  onChange: (chosen: readonly string[]) => void
}) {
  if (several)
    return (
      <CheckboxGroup
        aria-label={label}
        value={[...chosen]}
        disabled={disabled}
        onValueChange={onChange}
        className={ROWS}
      >
        {rows.map((row) => (
          <Checkbox.Root
            key={row.value}
            value={row.value}
            name={row.value}
            aria-label={row.label}
            className={ROW}
          >
            <RowContent row={row} mark={CHECK_MARK} />
          </Checkbox.Root>
        ))}
      </CheckboxGroup>
    )
  return (
    <RadioGroup
      aria-label={label}
      value={chosen[0] ?? null}
      disabled={disabled}
      onValueChange={(value) => onChange([String(value)])}
      className={ROWS}
    >
      {rows.map((row) => (
        <Radio.Root key={row.value} value={row.value} aria-label={row.label} className={ROW}>
          <RowContent row={row} mark={ROUND_MARK} />
        </Radio.Root>
      ))}
    </RadioGroup>
  )
}
