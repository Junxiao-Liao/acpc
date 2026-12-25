import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import { RemoteSignInForm } from './RemoteSignInForm'
import { remoteProblem } from './remoteState'
import type { RemoteControl } from './useRemoteControl'

const TEXT = STRINGS.remoteControl

export function RemoteControlDialog({ remote }: { remote: RemoteControl }) {
  const cancel = () => {
    if (remote.connecting) remote.stop()
    remote.close()
  }
  return (
    <Dialog open onClose={cancel} title={TEXT.name} description={TEXT.purpose}>
      <RemoteSignInForm
        account={remote.account}
        problem={remote.problem ?? remoteProblem(remote.status)}
        onSignedIn={async () => {
          const problem = await remote.connect()
          if (problem === null) remote.close()
          return problem
        }}
      />
    </Dialog>
  )
}
