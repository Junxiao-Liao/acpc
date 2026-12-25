import { Circle, CircleCheck, CircleMinus, type LucideIcon } from 'lucide-react'

import { classNames } from '../../../interface/classNames'
import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import type { QuestionState, ResearchQuestion } from './researchTypes'

const MARKS: Record<QuestionState, { icon: LucideIcon; color: string; text: string }> = {
  answered: { icon: CircleCheck, color: 'text-accent', text: 'text-text-secondary' },
  open: { icon: Circle, color: 'text-text-tertiary', text: '' },
  unanswered: { icon: CircleMinus, color: 'text-text-tertiary', text: 'text-text-tertiary' },
}

export function QuestionList({ questions }: { questions: readonly ResearchQuestion[] }) {
  if (questions.length === 0) return null
  return (
    <ol className="px-4 pb-3">
      {questions.map(({ text, state }, index) => {
        const mark = MARKS[state]
        return (
          <li key={`question-${String(index)}`} className="flex items-start gap-3 py-1">
            <Icon icon={mark.icon} className={classNames('mt-0.5', mark.color)} />
            <span className={classNames('min-w-0 wrap-anywhere', mark.text)}>
              <span className="sr-only">
                {STRINGS.research.questionStates[state]}
                {STRINGS.common.separators.colon}
              </span>
              {text}
            </span>
          </li>
        )
      })}
    </ol>
  )
}
