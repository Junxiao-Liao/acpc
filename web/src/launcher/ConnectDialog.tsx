import { type FormEvent, useId, useState } from 'react'

import { Button } from '../interface/actions/Button'
import { TextField } from '../interface/fields/TextField'
import { Dialog } from '../interface/overlays/Dialog'
import { STRINGS } from '../strings'

const TEXT = STRINGS.launcher

export function ConnectDialog({
  onConnect,
  onClose,
}: {
  onConnect: (address: string) => Promise<string | null>
  onClose: () => void
}) {
  const formId = useId()
  const [address, setAddress] = useState('')
  const [working, setWorking] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (working) return
    setWorking(true)
    setProblem(null)
    setProblem(await onConnect(address))
    setWorking(false)
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={TEXT.connect}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={formId} variant="primary" working={working}>
            {TEXT.connectButton}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={(event) => void submit(event)}>
        <TextField
          label={TEXT.address}
          inputMode="url"
          autoCapitalize="none"
          spellCheck={false}
          autoFocus
          required
          value={address}
          placeholder={TEXT.addressExample}
          onChange={(event) => setAddress(event.currentTarget.value)}
          error={problem ?? undefined}
        />
      </form>
    </Dialog>
  )
}
