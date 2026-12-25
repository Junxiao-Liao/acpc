import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'

export function RemoteControlDialog({
  onConnect,
  onClose,
}: {
  onConnect: (address: string, token: string) => Promise<string | null>
  onClose: () => void
}) {
  const formId = useId()
  const [address, setAddress] = useState('')
  const [token, setToken] = useState('')
  const [working, setWorking] = useState(false)
  const [error, setError] = useState<string | undefined>(undefined)
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (working) return
    setWorking(true)
    const problem = await onConnect(address, token)
    if (problem === null) {
      onClose()
      return
    }
    setError(problem)
    setWorking(false)
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={STRINGS.works.localConversation.remoteControl}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={formId} variant="primary" working={working}>
            {STRINGS.works.localConversation.connect}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        <TextField
          label={STRINGS.works.localConversation.serverAddress}
          type="url"
          value={address}
          placeholder={STRINGS.works.localConversation.serverAddressPlaceholder}
          onChange={(event) => setAddress(event.currentTarget.value)}
          required
        />
        <TextField
          label={STRINGS.works.localConversation.accessToken}
          type="password"
          value={token}
          onChange={(event) => setToken(event.currentTarget.value)}
          error={error}
          required
        />
      </form>
    </Dialog>
  )
}
