import { Field } from '@base-ui/react/field'
import type { ComponentProps } from 'react'

import { classNames } from '../classNames'
import { FIELD_CONTROL, FieldFrame } from './FieldFrame'

export function TextArea({
  label,
  hideLabel,
  detail,
  error,
  startsWithOneLine = false,
  className,
  ...rest
}: Omit<ComponentProps<'textarea'>, 'style'> & {
  label: string
  hideLabel?: boolean
  detail?: string
  error?: string
  startsWithOneLine?: boolean
}) {
  return (
    <FieldFrame label={label} hideLabel={hideLabel} detail={detail} error={error}>
      <Field.Control
        render={
          <textarea
            {...rest}
            className={classNames(
              FIELD_CONTROL,
              'field-sizing-content max-h-80 resize-none py-2',
              startsWithOneLine ? 'min-h-9 touch:min-h-11' : 'min-h-20',
              className,
            )}
          />
        }
      />
    </FieldFrame>
  )
}
