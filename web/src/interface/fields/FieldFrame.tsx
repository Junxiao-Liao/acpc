import { Field } from '@base-ui/react/field'
import type { ReactNode } from 'react'

import { classNames } from '../classNames'

export const FIELD_CONTROL =
  'w-full rounded-control border border-border-strong bg-surface px-3 text-interface text-text transition-colors hover:border-text-tertiary focus:border-accent focus:outline-1 focus:outline-accent focus:-outline-offset-1 disabled:opacity-50 data-invalid:border-danger touch:text-[1rem]'

export function FieldFrame({
  label,
  hideLabel = false,
  detail,
  error,
  children,
}: {
  label: string
  hideLabel?: boolean
  detail?: string
  error?: string
  children: ReactNode
}) {
  return (
    <Field.Root invalid={error !== undefined} className="flex w-full min-w-0 flex-col gap-1.5">
      <Field.Label className={classNames('text-interface font-medium', hideLabel && 'sr-only')}>
        {label}
      </Field.Label>
      {children}
      {error !== undefined && (
        <Field.Error match className="text-meta text-danger">
          {error}
        </Field.Error>
      )}
      {error === undefined && detail !== undefined && (
        <Field.Description className="text-meta text-text-tertiary italic">
          {detail}
        </Field.Description>
      )}
    </Field.Root>
  )
}
