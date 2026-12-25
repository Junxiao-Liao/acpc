import { classNames } from '../../../interface/classNames'

export type Fact = { label: string; value: string | null | undefined; code?: boolean }

export function Facts({ facts }: { facts: readonly Fact[] }) {
  const known = facts.filter(({ value }) => typeof value === 'string' && value !== '')
  if (known.length === 0) return null
  return (
    <dl className="grid w-full grid-cols-[max-content_minmax(0,1fr)] gap-x-6 gap-y-2">
      {known.map(({ label, value, code }) => (
        <div key={label} className="contents">
          <dt className="text-text-tertiary">{label}</dt>
          <dd className={classNames('wrap-anywhere', code === true && 'font-mono text-meta')}>
            {value}
          </dd>
        </div>
      ))}
    </dl>
  )
}
