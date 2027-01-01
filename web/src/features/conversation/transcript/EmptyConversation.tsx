import { SlidersHorizontal } from 'lucide-react'

import { Button } from '../../../interface/actions/Button'
import { STRINGS } from '../../../strings'

type Fact = { label: string; value: string }

export function EmptyConversation({
  title,
  facts,
  onChooseModel,
}: {
  title: string
  facts: readonly Fact[]
  onChooseModel?: () => void
}) {
  const known = facts.filter(({ value }) => value !== '')
  return (
    <div className="mx-auto flex w-full max-w-lg flex-col items-center px-2 py-10 text-center sm:py-16">
      <p className="text-meta font-medium tracking-wide text-text-tertiary">{title}</p>
      <h2 className="mt-3 text-title font-semibold tracking-tight text-balance">
        {STRINGS.chat.emptyConversation.title}
      </h2>
      <p className="mt-2 text-body text-text-secondary">{STRINGS.chat.emptyConversation.hint}</p>
      {known.length > 0 && (
        <dl className="mt-6 flex flex-wrap items-center justify-center gap-x-4 gap-y-2 text-meta text-text-secondary">
          {known.map(({ label, value }) => (
            <div key={label} className="flex items-center gap-1.5">
              <dt className="text-text-tertiary">{label}</dt>
              <dd className="font-medium text-text">{value}</dd>
            </div>
          ))}
        </dl>
      )}
      {onChooseModel !== undefined && (
        <div className="mt-6">
          <Button variant="secondary" size="small" icon={SlidersHorizontal} onClick={onChooseModel}>
            {STRINGS.chat.emptyConversation.chooseModel}
          </Button>
        </div>
      )}
    </div>
  )
}
