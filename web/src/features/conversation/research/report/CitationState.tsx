import { Check, CircleDashed, type LucideIcon, TriangleAlert } from 'lucide-react'

import { classNames } from '../../../../interface/classNames'
import { Icon } from '../../../../interface/Icon'
import { joinParts, STRINGS } from '../../../../strings'
import type { Citation, CitationState } from '../researchTypes'
import { citationCounts } from '../sources'

const TEXT = STRINGS.research

const STATES: Record<CitationState, { icon: LucideIcon; color: string }> = {
  supported: { icon: Check, color: 'text-success' },
  not_checked: { icon: CircleDashed, color: 'text-text-secondary' },
  not_supported: { icon: TriangleAlert, color: 'text-warning' },
}

export const citationText = ({ state, reason }: Pick<Citation, 'state' | 'reason'>): string =>
  reason === undefined ? TEXT.passages[state] : TEXT.because(TEXT.passages[state], reason)

export function CitationStateLine({ citation }: { citation: Pick<Citation, 'state' | 'reason'> }) {
  const { icon, color } = STATES[citation.state]
  return (
    <span className={classNames('flex gap-1.5 text-meta', color)}>
      <Icon icon={icon} className="mt-0.5 size-3.5" />
      <span className="min-w-0 wrap-anywhere">{citationText(citation)}</span>
    </span>
  )
}

function countsOf(citations: readonly Citation[]): readonly (string | false)[] {
  const { notChecked, notSupported } = citationCounts(citations)
  if (notChecked === citations.length) return [TEXT.nothingChecked]
  return [
    notSupported > 0 && TEXT.citationsNotSupported(notSupported),
    notChecked > 0 && TEXT.citationsNotChecked(notChecked),
  ]
}

export function CitationCounts({
  citations,
  others = [],
}: {
  citations: readonly Citation[]
  others?: readonly string[]
}) {
  const text =
    citations.length === 0 ? TEXT.nothingCited : joinParts([...countsOf(citations), ...others])
  return text === '' ? null : <span className="text-meta text-text-secondary">{text}</span>
}
