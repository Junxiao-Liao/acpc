import { useRef, useState } from 'react'
import { STRINGS } from '../../strings'
import type { ActiveTurn, SecretTurns } from '../projection/turnProjection'

function StopTurn({ turn, stop }: { turn: ActiveTurn; stop: (id: string) => Promise<boolean> }) {
  const locked = useRef(false)
  const [busy, setBusy] = useState(false)
  const requestStop = async () => {
    if (locked.current || turn.stopping) return
    locked.current = true
    setBusy(true)
    if (!(await stop(turn.id))) {
      locked.current = false
      setBusy(false)
    }
  }
  return (
    <button
      type="button"
      className="quiet-button"
      disabled={busy || turn.stopping}
      onClick={() => void requestStop()}
    >
      {turn.stopping
        ? STRINGS.chat.turnControls.stopRequested
        : STRINGS.chat.turnControls.stopReply}
    </button>
  )
}

export function SecretTurnControls({
  turns,
  stop,
}: {
  turns: SecretTurns
  stop: (id: string) => Promise<boolean>
}) {
  if (turns.active === null && turns.waiting === 0 && !turns.cancelled) return null
  return (
    <section className="secret-turns" aria-label={STRINGS.chat.turnControls.ariaLabel}>
      <div role="status" className="secret-turn-status">
        {turns.active !== null && (
          <span>
            {turns.active.stopping
              ? STRINGS.chat.turnControls.stoppingReply
              : STRINGS.chat.turnControls.replyInProgress}
          </span>
        )}
        {turns.waiting > 0 && <span>{STRINGS.chat.turnControls.queuedPrompts(turns.waiting)}</span>}
        {turns.cancelled && (
          <span>
            {turns.active === null
              ? STRINGS.chat.turnControls.replyCancelled
              : STRINGS.chat.turnControls.previousReplyCancelled}
          </span>
        )}
      </div>
      {turns.active !== null && <StopTurn key={turns.active.id} turn={turns.active} stop={stop} />}
    </section>
  )
}
