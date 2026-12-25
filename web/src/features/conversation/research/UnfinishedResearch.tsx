import { CirclePause, CircleX, Clock, GlobeOff, type LucideIcon, Telescope } from 'lucide-react'

import { classNames } from '../../../interface/classNames'
import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import { ContinueResearch } from './ContinueResearch'
import { QuestionList } from './QuestionList'
import { ResearchFooter } from './ResearchFooter'
import { lastingText, nothingFound } from './researchText'
import type { Research, ResearchEnd, ResearchEndReason } from './researchTypes'

const TEXT = STRINGS.research

const ICONS: Record<ResearchEndReason, LucideIcon> = {
  completed: Telescope,
  time_limit: Clock,
  no_web_access: GlobeOff,
  stopped: CirclePause,
  failed: CircleX,
}

export function UnfinishedResearch({
  research,
  end,
  latest,
}: {
  research: Research
  end: ResearchEnd
  latest: boolean
}) {
  const failed = end.reason === 'failed'
  return (
    <section
      aria-label={TEXT.of(research.question)}
      className="rounded-card border border-border bg-surface"
    >
      <header className="flex gap-3 px-4 py-3">
        <Icon
          icon={ICONS[end.reason]}
          className={classNames('mt-0.5', failed ? 'text-danger' : 'text-text-tertiary')}
        />
        <div className="min-w-0 flex-1">
          <h3 className="font-medium">{TEXT.ends[end.reason]}</h3>
          {end.message !== undefined && (
            <p className="mt-0.5 text-text-secondary wrap-anywhere">{end.message}</p>
          )}
        </div>
      </header>
      <QuestionList questions={research.questions} />
      {latest && <ContinueResearch research={research} className="px-4 pb-4 pl-11 empty:hidden" />}
      {!nothingFound(research) && (
        <ResearchFooter research={research} time={lastingText(end.seconds)} />
      )}
    </section>
  )
}
