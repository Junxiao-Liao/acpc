import { STRINGS } from '../../strings'
import { Button } from '../actions/Button'
import { Dialog } from './Dialog'

export function ConfirmDialog({
  open,
  title,
  text,
  confirm,
  danger = false,
  working = false,
  onConfirm,
  onClose,
}: {
  open: boolean
  title: string
  text?: string
  confirm: string
  danger?: boolean
  working?: boolean
  onConfirm: () => void
  onClose: () => void
}) {
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={title}
      description={text}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button variant={danger ? 'danger' : 'primary'} working={working} onClick={onConfirm}>
            {confirm}
          </Button>
        </>
      }
    />
  )
}
