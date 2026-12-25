import { ChevronRight } from 'lucide-react'

import { Icon } from '../../../interface/Icon'
import { joinParts, STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import type { Research } from './researchTypes'
import { SourceStack } from './SourceIcon'
import { sourcesOf } from './sources'

export function ResearchFooter({ research, time }: { research: Research; time: string }) {
  const { openResearch } = useConversationContext()
  const sources = sourcesOf(research)
  return (
    <button
      type="button"
      onClick={() => openResearch?.(research.turnId)}
      className="flex min-h-11 w-full items-center gap-2.5 rounded-b-card border-t border-border px-4 text-left text-meta text-text-secondary transition-colors hover:bg-surface-hover hover:text-text focus-visible:-outline-offset-2"
    >
      <SourceStack sources={sources} />
      <span className="min-w-0 flex-1 truncate tabular-nums">
        {joinParts([sources.length > 0 && STRINGS.research.sources(sources.length), time])}
      </span>
      {STRINGS.research.activity}
      <Icon icon={ChevronRight} className="text-text-tertiary" />
    </button>
  )
}
