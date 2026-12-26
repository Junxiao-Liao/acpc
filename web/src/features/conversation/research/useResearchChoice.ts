import { useCallback, useMemo, useState } from 'react'

import type { ResearchDepth, ResearchRequest } from './researchTypes'

export type ResearchChoice = {
  depth: ResearchDepth | null
  choose: (depth: ResearchDepth | null) => void
  restore: (request: ResearchRequest) => void
}

type Deliver = (request: ResearchRequest | undefined) => Promise<boolean>

export function useResearchChoice(offered: boolean): {
  choice: ResearchChoice | undefined
  sendWith: (deliver: Deliver) => Promise<boolean>
} {
  const [request, restore] = useState<ResearchRequest | null>(null)
  const chosen = offered ? request : null
  const choice = useMemo((): ResearchChoice | undefined => {
    if (!offered) return undefined
    return {
      depth: chosen?.depth ?? null,
      choose: (depth) => restore((known) => (depth === null ? null : { ...known, depth })),
      restore,
    }
  }, [offered, chosen])
  const sendWith = useCallback(
    async (deliver: Deliver) => {
      restore(null)
      const sent = await deliver(chosen ?? undefined)
      if (!sent) restore((chosenSince) => chosenSince ?? chosen)
      return sent
    },
    [chosen],
  )
  return { choice, sendWith }
}
