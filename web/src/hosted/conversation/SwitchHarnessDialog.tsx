import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'

export function SwitchHarnessDialog({
  onSwitch,
  onClose,
}: {
  onSwitch: (harness: string) => Promise<boolean>
  onClose: () => void
}) {
  const formId = useId()
  const [harness, setHarness] = useState('')
  const [working, setWorking] = useState(false)
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    const target = harness.trim()
    if (target === '' || working) return
    setWorking(true)
    if (await onSwitch(target)) onClose()
    else setWorking(false)
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={STRINGS.works.localConversation.switchHarness}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={formId} variant="primary" working={working}>
            {STRINGS.works.localConversation.switch}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={(event) => void submit(event)}>
        <TextField
          label={STRINGS.chat.conversation.targetHarness}
          value={harness}
          maxLength={120}
          required
          placeholder={STRINGS.chat.conversation.targetHarnessPlaceholder}
          onChange={(event) => setHarness(event.currentTarget.value)}
        />
      </form>
    </Dialog>
  )
}
