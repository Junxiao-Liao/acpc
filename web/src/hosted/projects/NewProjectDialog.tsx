import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextArea } from '../../interface/fields/TextArea'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import { createProject, HostedError } from '../catalog/api'
import type { Project } from '../types'
import { TargetFields } from './TargetFields'

export function NewProjectDialog({
  onCreated,
  onClose,
}: {
  onCreated: (project: Project) => void
  onClose: () => void
}) {
  const formId = useId()
  const setIdentity = useHosted((state) => state.setIdentity)
  const [target, setTarget] = useState({ harness: '', model: '' })
  const [working, setWorking] = useState(false)
  const [error, setError] = useState<string | undefined>(undefined)

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    const title = String(form.get('title') ?? '').trim()
    if (title === '' || working) return
    setWorking(true)
    setError(undefined)
    try {
      onCreated(
        await createProject(title, String(form.get('instructions') ?? ''), {
          default_harness: target.harness || undefined,
          default_model: target.model || undefined,
        }),
      )
    } catch (failure) {
      if (failure instanceof HostedError && failure.status === 401) setIdentity(null)
      setError(STRINGS.errors.hosted.createProject)
      setWorking(false)
    }
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={STRINGS.projects.create}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={formId} variant="primary" working={working}>
            {STRINGS.projects.createButton}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        <TextField
          label={STRINGS.projects.name}
          name="title"
          maxLength={200}
          required
          error={error}
        />
        <TextArea
          label={STRINGS.projects.instructions}
          name="instructions"
          rows={4}
          maxLength={3000}
          placeholder={STRINGS.projects.instructionsPlaceholder}
        />
        <div className="flex flex-col gap-1.5">
          <span className="font-medium">{STRINGS.projects.defaults}</span>
          <TargetFields
            {...target}
            disabled={working}
            onChange={(harness, model) => setTarget({ harness, model })}
          />
        </div>
      </form>
    </Dialog>
  )
}
