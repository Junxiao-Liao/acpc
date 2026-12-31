import { useCallback, useMemo, useState } from 'react'

import type { ResearchRequest } from '../research/researchTypes'
import { type ResearchChoice, useResearchChoice } from '../research/useResearchChoice'
import { swarmPrompt } from './swarmCommand'

export type SwarmChoice = { chosen: boolean; choose: (chosen: boolean) => void }

type Deliver = (text: string, research: ResearchRequest | undefined) => Promise<boolean>

export function useTaskChoices(offered: { research: boolean; swarm: boolean }): {
  research: ResearchChoice | undefined
  swarm: SwarmChoice | undefined
  sendWith: (text: string, deliver: Deliver) => Promise<boolean>
} {
  const { choice, sendWith: sendWithResearch } = useResearchChoice(offered.research)
  const [wanted, setWanted] = useState(false)
  const chosen = offered.swarm && wanted

  const research = useMemo(
    (): ResearchChoice | undefined =>
      choice && {
        ...choice,
        choose: (depth) => {
          if (depth !== null) setWanted(false)
          choice.choose(depth)
        },
        restore: (request) => {
          setWanted(false)
          choice.restore(request)
        },
      },
    [choice],
  )
  const swarm = useMemo(
    (): SwarmChoice | undefined =>
      offered.swarm
        ? {
            chosen,
            choose: (next) => {
              if (next) choice?.choose(null)
              setWanted(next)
            },
          }
        : undefined,
    [offered.swarm, chosen, choice],
  )
  const sendWith = useCallback(
    async (text: string, deliver: Deliver) => {
      if (!chosen) return sendWithResearch((request) => deliver(text, request))
      setWanted(false)
      const sent = await deliver(swarmPrompt(text), undefined)
      if (!sent) setWanted(true)
      return sent
    },
    [chosen, sendWithResearch],
  )
  return { research, swarm, sendWith }
}
