import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'

export function RenameDialog({
  title,
  onRename,
  onClose,
}: {
  title: string
  onRename: (title: string) => void
  onClose: () => void
}) {
  const formId = useId()
  const [value, setValue] = useState(title)
  const submit = (event: FormEvent) => {
    event.preventDefault()
    onRename(value.trim())
    onClose()
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={STRINGS.works.newChat.rename}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={formId} variant="primary">
            {STRINGS.common.actions.save}
          </Button>
        </>
      }
    >
      <form id={formId} onSubmit={submit}>
        <TextField
          label={STRINGS.works.newChat.titleLabel}
          value={value}
          maxLength={200}
          onChange={(event) => setValue(event.currentTarget.value)}
        />
      </form>
    </Dialog>
  )
}
