import { Telescope } from 'lucide-react'

import { PillButton } from '../../../../interface/actions/PillButton'
import { Menu, MenuChoices } from '../../../../interface/overlays/Menu'
import { STRINGS } from '../../../../strings'
import type { ResearchDepth } from '../../research/researchTypes'
import type { ResearchChoice } from '../../research/useResearchChoice'
import { ChosenPill } from './ChosenPill'

const TEXT = STRINGS.research
const DEPTHS: readonly ResearchDepth[] = ['standard', 'deep']

export function ResearchPills({
  research,
  onRemoved,
}: {
  research: ResearchChoice
  onRemoved: () => void
}) {
  const { depth, choose } = research
  if (depth === null) return null
  const { name } = TEXT.depths[depth]
  return (
    <>
      <ChosenPill
        id="research"
        label={TEXT.name}
        icon={Telescope}
        remove={() => {
          choose(null)
          onRemoved()
        }}
      />
      <Menu
        side="top"
        trigger={
          <PillButton opens aria-label={TEXT.depth(name)}>
            {name}
          </PillButton>
        }
      >
        <MenuChoices
          value={depth}
          choices={DEPTHS.map((value) => ({
            value,
            label: TEXT.depths[value].name,
            description: TEXT.depths[value].limits,
          }))}
          onChange={choose}
        />
      </Menu>
    </>
  )
}
