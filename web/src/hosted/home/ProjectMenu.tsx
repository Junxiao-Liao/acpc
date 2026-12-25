import { Folder } from 'lucide-react'

import { PillButton } from '../../interface/actions/PillButton'
import { Menu, MenuChoices } from '../../interface/overlays/Menu'
import { joinParts, STRINGS } from '../../strings'
import type { Project } from '../types'

const NONE = ''

export function ProjectMenu({
  projects,
  projectId,
  onChange,
}: {
  projects: readonly Project[]
  projectId: string | null
  onChange: (projectId: string | null) => void
}) {
  if (projects.length === 0) return null
  const shown = projects.find(({ id }) => id === projectId)?.title
  return (
    <Menu
      side="top"
      trigger={
        <PillButton
          opens
          icon={Folder}
          aria-label={joinParts([STRINGS.home.project, shown], STRINGS.common.separators.colon)}
          className="max-w-56 shrink"
        >
          {shown ?? STRINGS.home.project}
        </PillButton>
      }
    >
      <MenuChoices
        value={projectId ?? NONE}
        choices={[
          { value: NONE, label: STRINGS.home.noProject },
          ...projects.map(({ id, title }) => ({ value: id, label: title })),
        ]}
        onChange={(id) => onChange(id === NONE ? null : id)}
      />
    </Menu>
  )
}
