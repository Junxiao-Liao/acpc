import { ArrowRight, ChevronRight, Download } from 'lucide-react'
import { useMemo } from 'react'

import { CopyButton } from '../../../interface/actions/CopyButton'
import { IconButton } from '../../../interface/actions/IconButton'
import { Icon } from '../../../interface/Icon'
import { joinParts, STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import { ContinueResearch } from './ContinueResearch'
import { CitationCounts } from './report/CitationState'
import { downloadReport } from './report/downloadReport'
import { readReport } from './report/reportText'
import { lastingText } from './researchText'
import type { Research, ResearchReport } from './researchTypes'
import { sourcesOf } from './sources'

const TEXT = STRINGS.research

function summaryOf(research: Research): string {
  const count = sourcesOf(research).length
  const sources = count === 0 ? '' : TEXT.sources(count)
  const lasting = lastingText(research.end?.seconds)
  const reason = research.end?.reason ?? 'completed'
  return reason === 'completed'
    ? TEXT.researched(sources, lasting)
    : joinParts([TEXT.ends[reason], TEXT.sourcesIn(sources, lasting)])
}

export function FinishedResearch({
  research,
  report,
  text,
  latest,
}: {
  research: Research
  report: ResearchReport
  text: string
  latest: boolean
}) {
  const { openResearch, openReport } = useConversationContext()
  const title = report.title === '' ? TEXT.report : report.title
  const { lead } = useMemo(() => readReport(text, report.citations), [text, report])
  return (
    <section aria-label={TEXT.of(research.question)} className="flex flex-col items-start gap-2">
      <button
        type="button"
        onClick={() => openResearch?.(research.turnId)}
        className="-ml-2 flex min-h-8 items-center gap-1 rounded-control px-2 text-text-secondary transition-colors hover:bg-surface-hover hover:text-text touch:min-h-11"
      >
        {summaryOf(research)}
        <Icon icon={ChevronRight} className="size-3.5 text-text-tertiary" />
      </button>
      <article className="relative w-full rounded-card border border-border bg-surface p-4 transition-colors has-[[data-open]:focus-visible]:outline-2 has-[[data-open]:focus-visible]:outline-accent hover:border-border-strong">
        <div className="flex items-start gap-2">
          <h3 className="min-w-0 flex-1 text-heading font-semibold text-balance wrap-anywhere">
            {title}
          </h3>
          <div className="relative z-1 -mt-0.5 -mr-1 flex">
            <CopyButton text={text} />
            <IconButton
              size="small"
              icon={Download}
              label={TEXT.download}
              onClick={() => downloadReport(report.title, text)}
            />
          </div>
        </div>
        <p className="mt-2 line-clamp-3 text-conversation text-text-secondary wrap-anywhere">
          {lead}
        </p>
        <div className="mt-3 flex items-end gap-3">
          <span className="min-w-0 flex-1">
            <CitationCounts citations={report.citations} />
          </span>
          <button
            type="button"
            data-open
            aria-label={TEXT.openReportNamed(title)}
            onClick={() => openReport?.(research.turnId)}
            className="flex shrink-0 items-center gap-1.5 font-medium outline-none after:absolute after:inset-0"
          >
            {TEXT.openReport}
            <Icon icon={ArrowRight} className="text-text-secondary" />
          </button>
        </div>
      </article>
      {latest && <ContinueResearch research={research} className="pt-1 empty:hidden" />}
    </section>
  )
}
