import { classNames } from '../../../../interface/classNames'
import { useMediaQuery } from '../../../frame/useMediaQuery'
import type { ResearchChoice } from '../../research/useResearchChoice'
import { ChosenPill, type ChosenThing } from './ChosenPill'
import { ResearchPills } from './ResearchPills'

const NARROW = '(max-width: 639px)'

export function ChosenPills({
  place,
  chosen,
  research,
}: {
  place: 'above' | 'beside'
  chosen: readonly ChosenThing[]
  research: ResearchChoice | undefined
}) {
  const fitting = useMediaQuery(NARROW) ? 'above' : 'beside'
  const researching = research !== undefined && research.depth !== null
  if (place !== fitting || (chosen.length === 0 && !researching)) return null
  return (
    <div
      className={classNames('flex min-w-0 items-center gap-1', place === 'above' && 'px-2 pt-1')}
    >
      {researching && <ResearchPills research={research} />}
      {chosen.map((thing) => (
        <ChosenPill key={thing.id} {...thing} />
      ))}
    </div>
  )
}
