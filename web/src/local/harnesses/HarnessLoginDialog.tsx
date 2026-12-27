import { harnessName } from '../../features/models/agentNames'
import { SignInSteps } from '../../features/sign-in/SignInSteps'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { LoginStatus } from '../api'

export function HarnessLoginDialog({
  harness,
  status,
  onClose,
}: {
  harness: string
  status: LoginStatus
  onClose: () => void
}) {
  return (
    <Dialog open onClose={onClose} title={STRINGS.harnesses.login.title(harnessName(harness))}>
      <div className="pb-3">
        <SignInSteps status={status} />
      </div>
    </Dialog>
  )
}
