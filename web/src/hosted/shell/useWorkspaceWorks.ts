import type { Dispatch, RefObject, SetStateAction } from 'react'
import { useCallback, useEffect, useState } from 'react'
import { STRINGS } from '../../strings'
import { listWorks } from '../catalog/api'
import type { RemoteWorkSummary } from '../types'

type WorkspaceWorksOptions = {
  lifetime: RefObject<AbortController | null>
  setCatalogNotice: Dispatch<SetStateAction<string | null>>
}

export function useWorkspaceWorks({ lifetime, setCatalogNotice }: WorkspaceWorksOptions) {
  const [works, setWorks] = useState<RemoteWorkSummary[] | null>(null)
  const refreshWorks = useCallback(async (): Promise<RemoteWorkSummary[]> => {
    const signal = lifetime.current?.signal
    try {
      const items = await listWorks(signal)
      if (!signal?.aborted && Array.isArray(items)) {
        setWorks(items)
        return items
      }
    } catch {
      if (!signal?.aborted)
        setCatalogNotice((current) => current ?? STRINGS.works.hostedWorkspace.liveWorkStatusStale)
    }
    return []
  }, [lifetime, setCatalogNotice])

  useEffect(() => {
    void refreshWorks()
  }, [refreshWorks])

  return { works, setWorks, refreshWorks }
}
