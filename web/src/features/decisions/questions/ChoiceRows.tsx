import { Checkbox } from '@base-ui/react/checkbox'
import { CheckboxGroup } from '@base-ui/react/checkbox-group'
import { Radio } from '@base-ui/react/radio'
import { RadioGroup } from '@base-ui/react/radio-group'
import { Check } from 'lucide-react'
import { type ReactNode, useRef } from 'react'

import { classNames } from '../../../interface/classNames'
import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import { CHOICE_ROW } from './choiceRowStyle'
import { type OwnAnswer, OwnAnswerRow } from './OwnAnswerRow'
import { OWN_ANSWER } from './questionAnswers'

export type ChoiceRow = { value: string; label: string; description?: string }

const ROWS = 'flex flex-col gap-1.5'

const MARK =
  'mt-0.5 flex size-4.5 shrink-0 items-center justify-center border border-text-tertiary bg-surface text-on-accent transition-colors group-data-checked/choice:border-accent group-data-checked/choice:bg-accent'

function RowContent({ row, mark }: { row: ChoiceRow; mark: ReactNode }) {
  return (
    <>
      {mark}
      <span className="min-w-0 flex-1 wrap-anywhere">
        <span className="font-medium group-data-checked/choice:font-bold">{row.label}</span>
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
    <Icon
      icon={Check}
      className="size-3.5 stroke-[2.5] opacity-0 group-data-checked/choice:opacity-100"
    />
  </span>
)

export function ChoiceRows({
  label,
  rows,
  own,
  several,
  chosen,
  disabled,
  onChange,
}: {
  label: string
  rows: readonly ChoiceRow[]
  own?: OwnAnswer
  several: boolean
  chosen: readonly string[]
  disabled: boolean
  onChange: (chosen: readonly string[]) => void
}) {
  const list = useRef<HTMLDivElement>(null)
  const last = rows.at(-1)?.value ?? ''
  const lastMark = (value: string) => (value === last ? '' : undefined)
  const ownRow = {
    chosen: chosen.includes(OWN_ANSWER),
    disabled,
    onLeaveUp: () => {
      if (!several) onChange([last])
      list.current?.querySelector<HTMLElement>('[data-last]')?.focus()
    },
  }
  if (several)
    return (
      <CheckboxGroup
        ref={list}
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
            data-last={lastMark(row.value)}
            className={CHOICE_ROW}
          >
            <RowContent row={row} mark={CHECK_MARK} />
          </Checkbox.Root>
        ))}
        {own !== undefined && (
          <OwnAnswerRow
            {...ownRow}
            own={own}
            onChoose={() => ownRow.chosen || onChange([...chosen, OWN_ANSWER])}
            mark={(focusText) => (
              <Checkbox.Root
                value={OWN_ANSWER}
                name={OWN_ANSWER}
                aria-label={STRINGS.chat.forms.somethingElse}
                onCheckedChange={(checked) => checked && focusText()}
              >
                {CHECK_MARK}
              </Checkbox.Root>
            )}
          />
        )}
      </CheckboxGroup>
    )
  return (
    <RadioGroup
      ref={list}
      aria-label={label}
      value={chosen[0] ?? null}
      disabled={disabled}
      onValueChange={(value) => onChange([String(value)])}
      className={ROWS}
    >
      {rows.map((row) => (
        <Radio.Root
          key={row.value}
          value={row.value}
          aria-label={row.label}
          data-last={lastMark(row.value)}
          className={CHOICE_ROW}
        >
          <RowContent row={row} mark={ROUND_MARK} />
        </Radio.Root>
      ))}
      {own !== undefined && (
        <OwnAnswerRow
          {...ownRow}
          own={own}
          onChoose={() => ownRow.chosen || onChange([OWN_ANSWER])}
          mark={(focusText) => (
            <Radio.Root
              value={OWN_ANSWER}
              aria-label={STRINGS.chat.forms.somethingElse}
              onFocus={focusText}
            >
              {ROUND_MARK}
            </Radio.Root>
          )}
        />
      )}
    </RadioGroup>
  )
}
