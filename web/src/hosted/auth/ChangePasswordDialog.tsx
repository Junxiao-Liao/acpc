import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { PasswordField } from '../../interface/fields/PasswordField'
import { Dialog } from '../../interface/overlays/Dialog'
import { useToast } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import { changePassword, failureWithReason } from '../catalog/api'
import { SHORTEST_PASSWORD } from './passwords'

const TEXT = STRINGS.auth

export function ChangePasswordDialog({ onClose }: { onClose: () => void }) {
  const form = useId()
  const toast = useToast()
  const [current, setCurrent] = useState('')
  const [next, setNext] = useState('')
  const [working, setWorking] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (working) return
    setWorking(true)
    setError(null)
    try {
      await changePassword(current, next)
      toast(TEXT.passwordChanged)
      onClose()
    } catch (failure) {
      setError(failureWithReason(TEXT.passwordNotChanged, failure))
      setWorking(false)
    }
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={TEXT.changePassword}
      description={TEXT.othersSignedOut}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={form} variant="primary" working={working}>
            {STRINGS.common.actions.save}
          </Button>
        </>
      }
    >
      <form id={form} onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        <PasswordField
          label={TEXT.currentPassword}
          autoComplete="current-password"
          required
          value={current}
          onChange={(event) => setCurrent(event.currentTarget.value)}
        />
        <PasswordField
          label={TEXT.newPassword}
          autoComplete="new-password"
          required
          minLength={SHORTEST_PASSWORD}
          value={next}
          onChange={(event) => setNext(event.currentTarget.value)}
        />
        <p role="alert" className="text-danger empty:hidden">
          {error}
        </p>
      </form>
    </Dialog>
  )
}
