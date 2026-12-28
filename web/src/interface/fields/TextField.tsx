import { Field } from '@base-ui/react/field'
import { type ComponentProps, type FormEvent, type ReactNode, useState } from 'react'

import { STRINGS } from '../../strings'
import { classNames } from '../classNames'
import { FIELD_CONTROL, FieldFrame } from './FieldFrame'

const TEXT = STRINGS.common.fields

export function TextField({
  label,
  hideLabel,
  detail,
  error,
  trailing,
  className,
  onChange,
  ...rest
}: Omit<ComponentProps<'input'>, 'style'> & {
  label: string
  hideLabel?: boolean
  detail?: string
  error?: string
  trailing?: ReactNode
}) {
  const [refusal, setRefusal] = useState<string | undefined>(undefined)
  const refuse = (event: FormEvent<HTMLInputElement>) => {
    event.preventDefault()
    const { form, validity, validationMessage } = event.currentTarget
    if (validity.valueMissing) setRefusal(TEXT.missing(label))
    else setRefusal(validationMessage)
    if (form?.querySelector('input:invalid') === event.currentTarget) event.currentTarget.focus()
  }
  return (
    <FieldFrame label={label} hideLabel={hideLabel} detail={detail} error={refusal ?? error}>
      <div className="relative">
        <Field.Control
          {...rest}
          onInvalid={refuse}
          onChange={(event) => {
            setRefusal(undefined)
            onChange?.(event)
          }}
          className={classNames(
            FIELD_CONTROL,
            'h-9 touch:h-11',
            trailing !== undefined && 'pr-10 touch:pr-12',
            className,
          )}
        />
        {trailing !== undefined && (
          <div className="absolute inset-y-0 right-1 flex items-center touch:right-0">
            {trailing}
          </div>
        )}
      </div>
    </FieldFrame>
  )
}
