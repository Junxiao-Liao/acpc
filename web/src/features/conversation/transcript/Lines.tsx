import type { ReactNode } from 'react'

import { STRINGS } from '../../../strings'
import type { RowOf } from '../timeline/rows'

export function QuietLine({ children }: { children: ReactNode }) {
  return (
    <p className="text-center text-meta text-text-tertiary text-balance wrap-anywhere">
      {children}
    </p>
  )
}

const OUTCOMES: Readonly<Record<string, string>> = STRINGS.steps.answers

export function AnswersLine({ row }: { row: RowOf<'answers'> }) {
  const outcome = OUTCOMES[row.outcome] ?? row.outcome
  if (row.answers.length === 0)
    return (
      <QuietLine>
        {outcome} {STRINGS.steps.quoted(row.question)}
      </QuietLine>
    )
  return (
    <dl className="ml-auto max-w-[85%] rounded-bubble bg-surface-hover px-4 py-3 md:max-w-[80%]">
      {row.answers.map(({ question, answer }) => (
        <div key={`${question}\n${answer}`} className="not-last:mb-2">
          <dt className="text-meta text-text-tertiary wrap-anywhere">
            {question === '' ? row.question : question}
          </dt>
          <dd className="wrap-anywhere whitespace-pre-wrap">{answer}</dd>
        </div>
      ))}
    </dl>
  )
}
