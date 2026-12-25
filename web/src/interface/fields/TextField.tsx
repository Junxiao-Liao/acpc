import { Field } from '@base-ui/react/field'
import type { ComponentProps } from 'react'

import { classNames } from '../classNames'
import { FIELD_CONTROL, FieldFrame } from './FieldFrame'

export function TextField({
  label,
  hideLabel,
  detail,
  error,
  className,
  ...rest
}: Omit<ComponentProps<'input'>, 'style'> & {
  label: string
  hideLabel?: boolean
  detail?: string
  error?: string
}) {
  return (
    <FieldFrame label={label} hideLabel={hideLabel} detail={detail} error={error}>
      <Field.Control {...rest} className={classNames(FIELD_CONTROL, 'h-9 touch:h-11', className)} />
    </FieldFrame>
  )
}
