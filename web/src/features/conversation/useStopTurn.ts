import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import type { ActiveTurn } from './timeline/turnState'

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

  const stopping = active !== null && (active.stopping || requested === activeId)
  const stop = useCallback(() => {
    if (activeId === null || locked.current === activeId || stopping) return
    locked.current = activeId
    setRequested(activeId)
    void requestStop(activeId).then((accepted) => {
      if (accepted || locked.current !== activeId) return
      locked.current = null
      setRequested(null)
    })
  }, [activeId, stopping, requestStop])
  return useMemo(
    () => (activeId === null ? undefined : { stopping, stop }),
    [activeId, stopping, stop],
  )
}
