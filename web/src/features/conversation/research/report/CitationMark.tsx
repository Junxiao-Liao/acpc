import { createPreviewHandle, PreviewTrigger } from '../../../../interface/overlays/PreviewCard'
import { STRINGS } from '../../../../strings'
import type { Citation, Passage } from '../researchTypes'
import { SourceIcon } from '../SourceIcon'
import { siteOf } from '../sources'
import { CitationStateLine, citationText } from './CitationState'

const TEXT = STRINGS.research

export type CitedPassage = { citation: Citation; passage: Passage | undefined }

export type CitationHandle = ReturnType<typeof createPreviewHandle<CitedPassage>>

export const createCitationHandle = (): CitationHandle => createPreviewHandle<CitedPassage>()

export function CitationMark({
  cited,
  handle,
  onShowSource,
}: {
  cited: CitedPassage
  handle: CitationHandle
  onShowSource: (number: number) => void
}) {
  const { citation, passage } = cited
  return (
    <PreviewTrigger
      handle={handle}
      payload={cited}
      trigger={
        <button
          type="button"
          data-source={citation.source}
          data-state={citation.state}
          aria-label={TEXT.mark(citation.source, passage?.title ?? '', citationText(citation))}
          onClick={() => onShowSource(citation.source)}
          className="citation-mark"
        >
          {citation.source}
          {citation.state === 'not_supported' && '!'}
        </button>
      }
    />
  )
}

export function CitationCard({ cited }: { cited: CitedPassage }) {
  const { citation, passage } = cited
  if (passage === undefined) return <CitationStateLine citation={citation} />
  const site = siteOf(passage.url)
  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-start gap-2.5">
        <SourceIcon site={site} />
        <div className="min-w-0">
          <p className="line-clamp-2 font-medium wrap-anywhere">{passage.title}</p>
          <p className="truncate text-meta text-text-tertiary">{site}</p>
        </div>
      </div>
      <blockquote className="line-clamp-6 border-l-2 border-border-strong pl-3 text-meta text-text-secondary wrap-anywhere whitespace-pre-wrap">
        {passage.excerpt}
      </blockquote>
      <CitationStateLine citation={citation} />
    </div>
  )
}
