import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { CopyButton } from '../../interface/actions/CopyButton'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import { newPassword, SHORTEST_PASSWORD } from '../auth/passwords'

const TEXT = STRINGS.administration.people

export function PersonDialog({
  person,
  working,
  onSave,
  onClose,
}: {
  person: string | null
  working: boolean
  onSave: (name: string, password: string) => Promise<boolean>
  onClose: () => void
}) {
  const form = useId()
  const [name, setName] = useState(person ?? '')
  const [password, setPassword] = useState(newPassword)
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (await onSave(name.trim(), password)) onClose()
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={person === null ? TEXT.add : TEXT.newPasswordTitle(person)}
      description={person === null ? TEXT.passItOn : TEXT.signedOutEverywhere}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={form} variant="primary" working={working}>
            {person === null ? TEXT.addButton : STRINGS.common.actions.save}
          </Button>
        </>
      }
    >
      <form id={form} onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        {person === null && (
          <TextField
            label={TEXT.name}
            required
            maxLength={64}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            value={name}
            onChange={(event) => setName(event.currentTarget.value)}
          />
        )}
        <TextField
          label={TEXT.password}
          required
          minLength={SHORTEST_PASSWORD}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          value={password}
          onChange={(event) => setPassword(event.currentTarget.value)}
          trailing={
            <CopyButton
              label={TEXT.copySignIn}
              text={TEXT.signInDetails(window.location.origin, name.trim(), password)}
            />
          }
        />
      </form>
    </Dialog>
  )
}
