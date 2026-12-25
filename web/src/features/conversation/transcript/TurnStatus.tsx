import { STRINGS } from '../../../strings'
import type { TurnState } from '../timeline/turnState'

const TEXT = STRINGS.chat.turnControls

function statusText({ active, cancelled }: TurnState, asking: boolean): string {
  if (active === null) return cancelled ? TEXT.replyCancelled : ''
  if (asking) return TEXT.waitsForAnswer
  return active.stopping ? TEXT.stoppingReply : TEXT.replyInProgress
}

export function TurnStatus({
  turns,
  asking,
  stepsRunning,
}: {
  turns: TurnState
  asking: boolean
  stepsRunning: boolean
}) {
  const { active } = turns
  const spoken = active === null || asking || (stepsRunning && !active.stopping)
  return (
    <div
      role="status"
      aria-label={TEXT.ariaLabel}
      className={active === null ? undefined : 'flex h-11 items-end text-text-tertiary'}
    >
      <p className={spoken ? 'sr-only' : 'flex h-8 animate-shimmer items-center'}>
        {statusText(turns, asking)}
      </p>
    </div>
  )
}
