import { Telescope } from 'lucide-react'

import { Button } from '../../../interface/actions/Button'
import { Icon } from '../../../interface/Icon'
import { StopIcon } from '../../../interface/StopIcon'
import { STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import { useClock } from '../panel/useClock'
import { QuestionList } from './QuestionList'
import { ResearchFooter } from './ResearchFooter'
import { happensNow, stepNow } from './researchText'
import type { Research } from './researchTypes'

const TEXT = STRINGS.research

export function RunningResearch({ research }: { research: Research }) {
  const { turn } = useConversationContext()
  const { startedAt } = research
  const now = useClock(startedAt !== undefined)
  const seconds =
    startedAt === undefined ? undefined : Math.max(0, Math.floor((now - startedAt) / 1000))
  return (
    <section
      aria-label={TEXT.of(research.question)}
      className="rounded-card border border-border bg-surface"
    >
      <p role="status" className="sr-only">
        {stepNow(research)}
      </p>
      <header className="flex items-center gap-3 py-2 pr-2 pl-4">
        <Icon icon={Telescope} className="animate-pulse-dot text-accent" />
        <h3 className="min-w-0 flex-1 truncate font-medium">{happensNow(research)}</h3>
        {turn !== undefined && (
          <Button
            variant="ghost"
            size="small"
            icon={StopIcon}
            disabled={turn.stopping}
            onClick={turn.stop}
          >
            {turn.stopping ? TEXT.stopping : TEXT.stop}
          </Button>
        )}
      </header>
      <QuestionList questions={research.questions} />
      <ResearchFooter research={research} time={seconds === undefined ? '' : TEXT.clock(seconds)} />
    </section>
  )
}
