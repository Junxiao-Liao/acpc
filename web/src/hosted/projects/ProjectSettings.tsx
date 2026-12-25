import { useEffect, useState } from 'react'

import { TextArea } from '../../interface/fields/TextArea'
import { useToast } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import { updateProject } from '../catalog/api'
import type { Project } from '../types'
import { ProjectFiles } from './ProjectFiles'
import { TargetFields } from './TargetFields'

export function ProjectSettings({
  project,
  onChanged,
}: {
  project: Project
  onChanged: () => void
}) {
  const toast = useToast()
  const [instructions, setInstructions] = useState(project.instructions)
  const [saved, setSaved] = useState(false)
  useEffect(() => setInstructions(project.instructions), [project.instructions])

  const save = async (patch: Parameters<typeof updateProject>[1]) => {
    try {
      await updateProject(project.id, patch)
      setSaved(true)
      onChanged()
    } catch {
      toast(STRINGS.errors.project.updateDefaults, 'error')
    }
  }
  return (
    <div className="flex flex-col gap-7">
      <TextArea
        label={STRINGS.projects.instructions}
        rows={5}
        maxLength={3000}
        value={instructions}
        placeholder={STRINGS.projects.instructionsPlaceholder}
        onChange={(event) => {
          setSaved(false)
          setInstructions(event.currentTarget.value)
        }}
        onBlur={() => {
          if (instructions !== project.instructions) void save({ instructions })
        }}
      />
      <section aria-label={STRINGS.projects.defaults}>
        <h2 className="mb-1.5 font-medium">{STRINGS.projects.defaults}</h2>
        <TargetFields
          harness={project.default_harness ?? ''}
          model={project.default_model ?? ''}
          onChange={(harness, model) =>
            void save({ default_harness: harness, default_model: model })
          }
        />
      </section>
      <ProjectFiles projectId={project.id} />
      <p role="status" className="text-meta text-text-tertiary">
        {saved && STRINGS.projects.saved}
      </p>
    </div>
  )
}
