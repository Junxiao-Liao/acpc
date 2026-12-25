import type { ReactNode } from 'react'

import { classNames } from '../../../interface/classNames'

export type Fact = { label: string; value: string | null | undefined; code?: boolean }

export function FactRow({
  label,
  code = false,
  children,
}: {
  label: string
  code?: boolean
  children: ReactNode
}) {
  return (
    <div className="flex items-baseline justify-between gap-6">
      <dt className="shrink-0 text-text-tertiary">{label}</dt>
      <dd
        className={classNames(
          'min-w-0 text-right tabular-nums wrap-anywhere',
          code && 'font-mono text-meta',
        )}
      >
        {children}
      </dd>
    </div>
  )
}

export function Facts({ facts }: { facts: readonly Fact[] }) {
  const known = facts.filter(({ value }) => typeof value === 'string' && value !== '')
  if (known.length === 0) return null
  return (
    <dl className="flex flex-col gap-2.5">
      {known.map(({ label, value, code }) => (
        <FactRow key={label} label={label} code={code}>
          {value}
        </FactRow>
      ))}
    </dl>
  )
}
