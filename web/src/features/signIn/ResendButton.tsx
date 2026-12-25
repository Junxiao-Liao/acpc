import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'

export function ResendButton({
  wait,
  disabled,
  onSend,
}: {
  wait: number
  disabled: boolean
  onSend: () => void
}) {
  return (
    <Button variant="ghost" size="small" disabled={disabled || wait > 0} onClick={onSend}>
      {wait > 0 ? STRINGS.auth.resendIn(wait) : STRINGS.auth.resendCode}
    </Button>
  )
}
