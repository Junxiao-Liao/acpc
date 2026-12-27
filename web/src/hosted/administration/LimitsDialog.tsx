import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { SpaceLimits } from './api'

const TEXT = STRINGS.administration.server

const FIELDS = [
  { name: 'chat_mb', label: TEXT.chatLimit },
  { name: 'person_mb', label: TEXT.personLimit },
  { name: 'everybody_mb', label: TEXT.everybodyLimit },
] as const

export function LimitsDialog({
  limits,
  working,
  onSave,
  onClose,
}: {
  limits: SpaceLimits
  working: boolean
  onSave: (limits: SpaceLimits) => Promise<boolean>
  onClose: () => void
}) {
  const form = useId()
  const [entered, setEntered] = useState<SpaceLimits>(limits)
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (await onSave(entered)) onClose()
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={TEXT.changeLimits}
      description={TEXT.limitsText}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={form} variant="primary" working={working}>
            {STRINGS.common.actions.save}
          </Button>
        </>
      }
    >
      <form id={form} className="flex flex-col gap-4" onSubmit={(event) => void submit(event)}>
        {FIELDS.map(({ name, label }) => (
          <TextField
            key={name}
            label={TEXT.inMegabytes(label)}
            type="number"
            inputMode="numeric"
            required
            min={10}
            value={Number.isNaN(entered[name]) ? '' : entered[name]}
            onChange={(event) =>
              setEntered({ ...entered, [name]: event.currentTarget.valueAsNumber })
            }
          />
        ))}
      </form>
    </Dialog>
  )
}
