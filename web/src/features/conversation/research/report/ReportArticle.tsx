import { memo, useMemo, useState } from 'react'

import { PreviewCard } from '../../../../interface/overlays/PreviewCard'
import { joinParts, STRINGS } from '../../../../strings'
import { renderTokens } from '../../markdown/renderTokens'
import type { Research, ResearchReport } from '../researchTypes'
import { type Source, sourceCount } from '../sources'
import { CitationCard, CitationMark, createCitationHandle } from './CitationMark'
import { CitationCounts } from './CitationState'
import { PrintedSources } from './PrintedSources'
import { CITATION, type ReportText } from './reportText'

const TEXT = STRINGS.research

export const ReportArticle = memo(function ReportArticle({
  research,
  report,
  text,
  sources,
  onShowSource,
}: {
  research: Research
  report: ResearchReport
  text: ReportText
  sources: readonly Source[]
  onShowSource: (number: number) => void
}) {
  const [handle] = useState(createCitationHandle)
  const body = useMemo(() => {
    const passages = new Map(research.passages.map((passage) => [passage.id, passage]))
    return renderTokens(text.tokens, {
      [CITATION]: (token, key) => {
        const citation = report.citations[Number(token.meta?.position)]
        if (citation === undefined) return token.content
        const cited = { citation, passage: passages.get(citation.passage) }
        return <CitationMark key={key} cited={cited} handle={handle} onShowSource={onShowSource} />
      },
    })
  }, [research.passages, report, text, handle, onShowSource])
  const cited = sourceCount(research)
  return (
    <article className="mx-auto w-full max-w-2xl">
      <h1 className="text-title font-semibold text-balance wrap-anywhere md:text-[1.75rem] md:leading-9">
        {report.title}
      </h1>
      <div className="mt-3 mb-7 flex flex-col gap-0.5 border-b border-border pb-5 text-meta text-text-secondary">
        <p>
          {joinParts([
            cited > 0 && TEXT.sources(cited),
            report.checkedBy !== undefined && TEXT.checkedBy(report.checkedBy),
          ])}
        </p>
        <CitationCounts
          citations={report.citations}
          others={report.uncitedParagraphs > 0 ? [TEXT.uncited(report.uncitedParagraphs)] : []}
        />
      </div>
      <div className="markdown-body report-body">{body}</div>
      <PrintedSources sources={sources} />
      <PreviewCard handle={handle}>{(cited) => <CitationCard cited={cited} />}</PreviewCard>
    </article>
  )
})
