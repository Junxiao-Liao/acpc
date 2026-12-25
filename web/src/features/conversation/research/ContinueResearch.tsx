import { Button } from '../../../interface/actions/Button'
import { STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import { canContinue, nothingFound } from './researchText'
import type { Research } from './researchTypes'

export function ContinueResearch({
  research,
  className,
}: {
  research: Research
  className?: string
}) {
  const { sendAgain } = useConversationContext()
  const { turnId, question, depth } = research
  if (sendAgain === undefined || !canContinue(research)) return null
  const fromTheStart = nothingFound(research)
  if (fromTheStart && question === '') return null
  return (
    <div className={className}>
      <Button
        onClick={() =>
          fromTheStart
            ? sendAgain(question, { depth })
            : sendAgain(STRINGS.research.continueText, { depth, continues: turnId })
        }
      >
        {fromTheStart ? STRINGS.common.actions.retry : STRINGS.research.continue}
      </Button>
    </div>
  )
}
