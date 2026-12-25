import { ExternalLink } from 'lucide-react'
import { useState } from 'react'

import { classNames } from '../../../interface/classNames'
import { Icon } from '../../../interface/Icon'
import { joinParts, STRINGS } from '../../../strings'
import { safeAddress } from '../markdown/safeAddress'
import { CitationStateLine } from './report/CitationState'
import type { Citation } from './researchTypes'
import { SourceIcon } from './SourceIcon'
import { isCited, type Source, type SourcePassage } from './sources'

const TEXT = STRINGS.research

const LONG_PASSAGE_CHARS = 180

const differentStates = (citations: readonly Citation[]): Citation[] => [
  ...new Map(
    citations.map((citation) => [`${citation.state} ${citation.reason ?? ''}`, citation]),
  ).values(),
]

function PassageQuote({ passage, citations }: SourcePassage) {
  const [whole, setWhole] = useState(false)
  const long = passage.excerpt.length > LONG_PASSAGE_CHARS
  return (
    <li className="flex flex-col gap-1">
      <blockquote
        className={classNames(
          'border-l-2 border-border-strong pl-3 text-meta text-text-secondary wrap-anywhere whitespace-pre-wrap',
          long && !whole && 'line-clamp-3',
        )}
      >
        {passage.excerpt}
      </blockquote>
      {long && (
        <button
          type="button"
          aria-expanded={whole}
          onClick={() => setWhole(!whole)}
          className="self-start pl-3.5 text-meta text-text-tertiary underline-offset-2 hover:text-text hover:underline touch:min-h-11"
        >
          {whole ? TEXT.shortPassage : TEXT.wholePassage}
        </button>
      )}
      {differentStates(citations).map((citation) => (
        <span key={`${citation.state} ${citation.reason ?? ''}`} className="pl-3.5">
          <CitationStateLine citation={citation} />
        </span>
      ))}
    </li>
  )
}

function SourceTitle({ source }: { source: Source }) {
  const address = safeAddress(source.url)
  const style = 'font-medium wrap-anywhere'
  if (address === undefined) return <span className={style}>{source.title}</span>
  const lastWord = /\S{0,24}$/.exec(source.title)?.[0] ?? ''
  const beginning = source.title.slice(0, source.title.length - lastWord.length)
  return (
    <a
      href={address}
      target="_blank"
      rel="noopener noreferrer"
      className={classNames(style, 'group/link underline-offset-2 hover:underline')}
    >
      {beginning}
      <span className="whitespace-nowrap">
        {lastWord}
        <Icon
          icon={ExternalLink}
          className="ml-1.5 inline size-3.5 align-[-0.1em] text-text-tertiary opacity-0 transition-opacity group-hover/link:opacity-100 group-focus-visible/link:opacity-100 touch:opacity-100"
        />
      </span>
    </a>
  )
}

export const sourceElementId = (number: number): string => `report-source-${String(number)}`

function SourceEntry({
  source,
  found,
  onShowInText,
}: {
  source: Source
  found: boolean
  onShowInText?: (number: number) => void
}) {
  const { number } = source
  return (
    <li
      id={number === undefined ? undefined : sourceElementId(number)}
      tabIndex={-1}
      className={classNames(
        'flex gap-3 rounded-control px-3 py-2.5 transition-colors outline-none',
        found && 'bg-accent-soft',
      )}
    >
      {number === undefined || onShowInText === undefined ? (
        <SourceIcon site={source.site} />
      ) : (
        <button
          type="button"
          aria-label={TEXT.showInText(number)}
          onClick={() => onShowInText(number)}
          className="citation-mark mt-px h-5 min-w-5 self-start"
        >
          {number}
        </button>
      )}
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <div className="min-w-0">
          <SourceTitle source={source} />
          <p className="text-meta text-text-tertiary wrap-anywhere">
            {joinParts([source.site, !source.opened && TEXT.notOpened])}
          </p>
        </div>
        <ul className="flex flex-col gap-2.5">
          {source.passages.map((passage) => (
            <PassageQuote key={passage.passage.id} {...passage} />
          ))}
        </ul>
      </div>
    </li>
  )
}

export function SourcesList({
  sources,
  found,
  onShowInText,
}: {
  sources: readonly Source[]
  found?: number
  onShowInText?: (number: number) => void
}) {
  const cited = sources.filter(isCited)
  const others = sources.filter((source) => !isCited(source))
  const entry = (source: Source) => (
    <SourceEntry
      key={source.address}
      source={source}
      found={found !== undefined && source.number === found}
      onShowInText={onShowInText}
    />
  )
  return (
    <>
      <ol className="flex flex-col gap-1">{cited.map(entry)}</ol>
      {others.length > 0 && (
        <>
          {cited.length > 0 && <h3 className="px-3 pt-5 pb-1 font-medium">{TEXT.notCited}</h3>}
          <ul className="flex flex-col gap-1">{others.map(entry)}</ul>
        </>
      )}
    </>
  )
}
