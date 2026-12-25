import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import { remoteProblem } from './remoteState'
import type { RemoteControl } from './useRemoteControl'

const TEXT = STRINGS.remoteControl

export function RemoteControlDialog({ remote }: { remote: RemoteControl }) {
  const formId = useId()
  const { account, status } = remote
  const [address, setAddress] = useState(account.address)
  const [token, setToken] = useState('')
  const [working, setWorking] = useState(false)
  const [error, setError] = useState(remoteProblem(status))
  const remembered = account.hasToken && address.trim() === account.address
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (working) return
    setWorking(true)
    setError(undefined)
    const problem = await remote.connect(address, token)
    setWorking(false)
    if (problem === null) remote.close()
    else setError(problem)
  }
  const cancel = () => {
    if (working) remote.stop()
    remote.close()
  }
  return (
    <Dialog
      open
      onClose={cancel}
      title={TEXT.name}
      description={TEXT.purpose}
      footer={
        <>
          <Button onClick={cancel}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={formId} variant="primary" working={working}>
            {TEXT.connect}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        <TextField
          label={TEXT.address}
          type="url"
          value={address}
          placeholder={TEXT.addressExample}
          onChange={(event) => setAddress(event.currentTarget.value)}
          required
        />
        <TextField
          label={TEXT.token}
          type="password"
          autoComplete="off"
          value={token}
          placeholder={remembered ? TEXT.remembered : undefined}
          onChange={(event) => setToken(event.currentTarget.value)}
          error={error}
          required={!remembered}
        />
      </form>
    </Dialog>
  )
}
