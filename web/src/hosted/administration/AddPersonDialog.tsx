import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'

const TEXT = STRINGS.administration.people

export function AddPersonDialog({
  working,
  onAdd,
  onClose,
}: {
  working: boolean
  onAdd: (email: string) => Promise<boolean>
  onClose: () => void
}) {
  const form = useId()
  const [email, setEmail] = useState('')
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (await onAdd(email.trim())) onClose()
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={TEXT.add}
      description={TEXT.signInAt(window.location.host)}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={form} variant="primary" working={working}>
            {TEXT.addButton}
          </Button>
        </>
      }
    >
      <form id={form} onSubmit={(event) => void submit(event)}>
        <TextField
          label={TEXT.email}
          type="email"
          inputMode="email"
          required
          autoComplete="off"
          autoCapitalize="none"
          placeholder={TEXT.emailPlaceholder}
          value={email}
          onChange={(event) => setEmail(event.currentTarget.value)}
        />
      </form>
    </Dialog>
  )
}
