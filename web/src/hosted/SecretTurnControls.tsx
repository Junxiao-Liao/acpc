import { useRef, useState } from 'react'

import type { ActiveTurn, SecretTurns } from './turnProjection'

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
    <button type="button" className="quiet-button" disabled={busy || turn.stopping} onClick={() => void requestStop()}>
      {turn.stopping ? 'Stop requested' : 'Stop reply'}
    </button>
  )
}

export function SecretTurnControls({ turns, stop }: { turns: SecretTurns; stop: (id: string) => Promise<boolean> }) {
  if (turns.active === null && turns.waiting === 0 && !turns.cancelled) return null
  return (
    <section className="secret-turns" aria-label="Secret Chat turns">
      <div role="status" className="secret-turn-status">
        {turns.active !== null && <span>{turns.active.stopping ? 'Stopping reply' : 'Reply in progress'}</span>}
        {turns.waiting > 0 && (
          <span>
            {turns.waiting} {turns.waiting === 1 ? 'prompt' : 'prompts'} queued
          </span>
        )}
        {turns.cancelled && <span>{turns.active === null ? 'Reply cancelled' : 'Previous reply cancelled'}</span>}
      </div>
      {turns.active !== null && <StopTurn key={turns.active.id} turn={turns.active} stop={stop} />}
    </section>
  )
}
