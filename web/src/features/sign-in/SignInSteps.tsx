import { CopyButton } from '../../interface/actions/CopyButton'
import { LinkButton } from '../../interface/actions/LinkButton'
import { Spinner } from '../../interface/feedback/Spinner'
import { STRINGS } from '../../strings'

const TEXT = STRINGS.harnesses.login

export type SignInStatus =
  | { state: 'pending' }
  | { state: 'awaiting_user'; url?: string; code?: string; message: string }
  | { state: 'succeeded'; message: string }
  | { state: 'failed'; message: string }

function WaitingForPerson({ url, code }: { url?: string; code?: string }) {
  return (
    <>
      {code !== undefined && (
        <div className="flex items-center justify-center gap-2 rounded-card bg-surface-hover py-4 pr-2 pl-4">
          <span className="font-mono text-title font-semibold tracking-widest">{code}</span>
          <CopyButton text={code} label={TEXT.copyCode} />
        </div>
      )}
      {url !== undefined && (
        <div className="flex items-center gap-1">
          <span className="grid flex-1">
            <LinkButton href={url} variant="primary" outside>
              {TEXT.open}
            </LinkButton>
          </span>
          <CopyButton text={url} label={TEXT.copyAddress} size="medium" />
        </div>
      )}
    </>
  )
}

export function SignInSteps({ status, waiting }: { status: SignInStatus; waiting?: string }) {
  const running = status.state === 'pending' || status.state === 'awaiting_user'
  const message = status.state === 'pending' ? TEXT.starting : status.message
  return (
    <div role="status" className="flex flex-col gap-4">
      {status.state === 'awaiting_user' && <WaitingForPerson {...status} />}
      <p className="flex items-center gap-2.5 text-text-secondary">
        {running && <Spinner />}
        <span className="min-w-0 wrap-anywhere">
          {status.state === 'awaiting_user' ? (waiting ?? message) : message}
        </span>
      </p>
    </div>
  )
}
