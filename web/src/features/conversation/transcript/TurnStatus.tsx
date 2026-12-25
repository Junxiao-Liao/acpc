import type { SecretTurns } from '../../../hosted/projection/turnProjection'
import { STRINGS } from '../../../strings'

function statusText(turns: SecretTurns): string {
  if (turns.active === null) return turns.cancelled ? STRINGS.chat.turnControls.replyCancelled : ''
  return turns.active.stopping
    ? STRINGS.chat.turnControls.stoppingReply
    : STRINGS.chat.turnControls.replyInProgress
}

export function TurnStatus({ turns, quiet = false }: { turns: SecretTurns; quiet?: boolean }) {
  const text = statusText(turns)
  return (
    <div
      role="status"
      aria-label={STRINGS.chat.turnControls.ariaLabel}
      className="text-interface text-text-tertiary"
    >
      {text !== '' && !quiet && (
        <p className={turns.active === null ? undefined : 'animate-shimmer'}>{text}</p>
      )}
    </div>
  )
}

export function QueuedMessages({ count }: { count: number }) {
  if (count === 0) return null
  return (
    <p role="status" className="px-4 pb-2 text-meta text-text-tertiary">
      {STRINGS.chat.turnControls.queuedPrompts(count)}
    </p>
  )
}
