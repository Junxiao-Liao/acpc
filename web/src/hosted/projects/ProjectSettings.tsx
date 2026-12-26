import { useEffect, useState } from 'react'

import { SaveMark, type SaveState } from '../../features/settings/SaveMark'
import { SettingBox } from '../../features/settings/SettingBox'
import { TextArea } from '../../interface/fields/TextArea'
import { useToast } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import { failureWithReason, updateProject } from '../catalog/api'
import type { Project, ProjectFileEntry } from '../types'
import { DefaultModel } from './DefaultModel'
import { ProjectFiles } from './ProjectFiles'

type Patch = Parameters<typeof updateProject>[1]

export function ProjectSettings({
  project,
  onChanged,
  onOpenFile,
}: {
  project: Project
  onChanged: () => void
  onOpenFile: (file: ProjectFileEntry) => void
}) {
  const tell = useProblem(useToast())
  const [instructions, setInstructions] = useState(project.instructions)
  const [saved, setSaved] = useState<{ part: string; state: SaveState } | null>(null)
  useEffect(() => setInstructions(project.instructions), [project.instructions])

  const save = async (part: string, patch: Patch) => {
    setSaved({ part, state: 'saving' })
    tell(null)
    try {
      await updateProject(project.id, patch)
      setSaved({ part, state: 'saved' })
      onChanged()
    } catch (error) {
      setSaved(null)
      tell(failureWithReason(STRINGS.errors.project.updateDefaults, error))
    }
  }
  const mark = (part: string) => (
    <SaveMark state={saved?.part === part ? saved.state : 'untouched'} />
  )
  return (
    <div className="divide-y divide-border self-start rounded-card border border-border bg-surface">
      <SettingBox title={STRINGS.projects.instructions} trailing={mark('instructions')}>
        <TextArea
          label={STRINGS.projects.instructions}
          hideLabel
          value={instructions}
          placeholder={STRINGS.projects.instructionsPlaceholder}
          onChange={(event) => {
            setSaved(null)
            setInstructions(event.currentTarget.value)
          }}
          onBlur={() => {
            if (instructions !== project.instructions) void save('instructions', { instructions })
          }}
        />
      </SettingBox>
      <ProjectFiles projectId={project.id} onOpen={onOpenFile} />
      <SettingBox title={STRINGS.projects.model} trailing={mark('target')}>
        <DefaultModel
          harness={project.default_harness ?? ''}
          model={project.default_model ?? ''}
          onChange={(harness, model) =>
            void save('target', { default_harness: harness, default_model: model })
          }
        />
      </SettingBox>
    </div>
  )
}
