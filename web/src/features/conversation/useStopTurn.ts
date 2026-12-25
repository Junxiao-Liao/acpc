import { useEffect, useRef, useState } from 'react'

import type { ActiveTurn } from '../../hosted/projection/turnProjection'

export type StopTurn = { stopping: boolean; stop: () => void }

export function useStopTurn(
  active: ActiveTurn | null,
  requestStop: (turnId: string) => Promise<boolean>,
): StopTurn | undefined {
  const locked = useRef<string | null>(null)
  const [requested, setRequested] = useState<string | null>(null)
  const activeId = active?.id ?? null

  useEffect(() => {
    if (locked.current !== activeId) {
      locked.current = null
      setRequested(null)
    }
  }, [activeId])

  if (active === null) return undefined
  const { id, stopping } = active
  return {
    stopping: stopping || requested === id,
    stop: () => {
      if (locked.current === id || stopping) return
      locked.current = id
      setRequested(id)
      void requestStop(id).then((accepted) => {
        if (accepted || locked.current !== id) return
        locked.current = null
        setRequested(null)
      })
    },
  }
}
