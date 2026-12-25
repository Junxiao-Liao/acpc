import { CopyButton } from '../../interface/actions/CopyButton'
import { Spinner } from '../../interface/feedback/Spinner'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { LoginStatus } from '../api'

function CopiedValue({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center gap-2 rounded-control border border-border bg-canvas py-1.5 pr-1.5 pl-3">
      <span className="min-w-0 flex-1 font-mono text-meta wrap-anywhere">{value}</span>
      <CopyButton text={value} label={label} />
    </div>
  )
}

export function HarnessLoginDialog({
  harness,
  status,
  onClose,
}: {
  harness: string
  status: LoginStatus
  onClose: () => void
}) {
  const running = status.state === 'pending' || status.state === 'awaiting_user'
  return (
    <Dialog open onClose={onClose} title={STRINGS.settings.login.title(harness)}>
      <div role="status" className="flex flex-col gap-3 pb-3">
        {status.state === 'awaiting_user' && status.url !== undefined && (
          <CopiedValue label={STRINGS.settings.login.copyAddress} value={status.url} />
        )}
        {status.state === 'awaiting_user' && status.code !== undefined && (
          <CopiedValue label={STRINGS.settings.login.copyCode} value={status.code} />
        )}
        <p className="flex items-center gap-2.5 text-text-secondary">
          {running && <Spinner />}
          <span className="min-w-0 wrap-anywhere">
            {status.state === 'pending' ? STRINGS.settings.login.starting : status.message}
          </span>
        </p>
      </div>
    </Dialog>
  )
}
