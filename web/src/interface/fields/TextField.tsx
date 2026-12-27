import { Field } from '@base-ui/react/field'
import { type ComponentProps, type FormEvent, useState } from 'react'

import { STRINGS } from '../../strings'
import { classNames } from '../classNames'
import { FIELD_CONTROL, FieldFrame } from './FieldFrame'

const TEXT = STRINGS.common.fields

export function TextField({
  label,
  hideLabel,
  detail,
  error,
  className,
  onChange,
  ...rest
}: Omit<ComponentProps<'input'>, 'style'> & {
  label: string
  hideLabel?: boolean
  detail?: string
  error?: string
}) {
  const [refusal, setRefusal] = useState<string | undefined>(undefined)
  const refuse = (event: FormEvent<HTMLInputElement>) => {
    event.preventDefault()
    const { form, type, validity, validationMessage, value } = event.currentTarget
    if (validity.valueMissing) setRefusal(TEXT.missing(label))
    else setRefusal(type === 'email' ? TEXT.notAnEmailAddress(value) : validationMessage)
    if (form?.querySelector('input:invalid') === event.currentTarget) event.currentTarget.focus()
  }
  return (
    <FieldFrame label={label} hideLabel={hideLabel} detail={detail} error={refusal ?? error}>
      <Field.Control
        {...rest}
        onInvalid={refuse}
        onChange={(event) => {
          setRefusal(undefined)
          onChange?.(event)
        }}
        className={classNames(FIELD_CONTROL, 'h-9 touch:h-11', className)}
      />
    </FieldFrame>
  )
}
