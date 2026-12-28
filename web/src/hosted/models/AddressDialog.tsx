import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'

const TEXT = STRINGS.administration.models

export function AddressDialog({
  name,
  address: known,
  working,
  onSave,
  onClose,
}: {
  name: string
  address: string | null
  working: boolean
  onSave: (address: string) => Promise<boolean>
  onClose: () => void
}) {
  const form = useId()
  const [address, setAddress] = useState(known ?? '')
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (await onSave(address.trim())) onClose()
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={TEXT.addressOf(name)}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={form} variant="primary" working={working}>
            {STRINGS.common.actions.save}
          </Button>
        </>
      }
    >
      <form id={form} onSubmit={(event) => void submit(event)}>
        <TextField
          label={TEXT.address}
          type="url"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="http://127.0.0.1:8080"
          value={address}
          onChange={(event) => setAddress(event.currentTarget.value)}
          className="font-mono"
        />
      </form>
    </Dialog>
  )
}
