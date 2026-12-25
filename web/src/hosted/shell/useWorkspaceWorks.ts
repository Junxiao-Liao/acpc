import type { RefObject } from 'react'
import { useCallback, useEffect, useState } from 'react'
import { listWorks } from '../catalog/api'
import type { RemoteWorkSummary } from '../types'

export function useWorkspaceWorks(lifetime: RefObject<AbortController | null>) {
  const [works, setWorks] = useState<RemoteWorkSummary[] | null>(null)
  const [failed, setFailed] = useState(false)
  const refreshWorks = useCallback(async (): Promise<RemoteWorkSummary[]> => {
    const signal = lifetime.current?.signal
    try {
      const items = await listWorks(signal)
      if (!signal?.aborted && Array.isArray(items)) {
        setWorks(items)
        setFailed(false)
        return items
      }
    } catch {
      if (!signal?.aborted) setFailed(true)
    }
    return []
  }, [lifetime])

  useEffect(() => {
    void refreshWorks()
  }, [refreshWorks])

  return { works, setWorks, worksFailed: failed, refreshWorks }
}
