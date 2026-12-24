import { useCallback, useEffect, useState } from 'react'
import type { Dispatch, RefObject, SetStateAction } from 'react'

import { listWorks } from '../catalog/api'
import { useHosted } from '../auth/store'
import type { Conversation, RemoteWorkSummary } from '../types'
import { STRINGS } from '../../strings'

type WorkspaceWorksOptions = {
  lifetime: RefObject<AbortController | null>
  select: (active: Conversation | null) => void
  setCatalogNotice: Dispatch<SetStateAction<string | null>>
}

export function useWorkspaceWorks({ lifetime, select, setCatalogNotice }: WorkspaceWorksOptions) {
  const [works, setWorks] = useState<RemoteWorkSummary[]>([])
  const refreshWorks = useCallback(async (): Promise<RemoteWorkSummary[]> => {
    const signal = lifetime.current?.signal
    try {
      const items = await listWorks(signal)
      if (!signal?.aborted && Array.isArray(items)) {
        setWorks(items)
        const current = useHosted.getState().active
        if (current?.kind === 'work') {
          const updated = items.find((item) => item.id === current.id)
          if (updated !== undefined && updated.controls !== current.controls) {
            select({ ...current, controls: updated.controls, harness: updated.harness, cwd: updated.cwd, title: updated.title })
          }
        }
        return items
      }
    } catch {
      if (!signal?.aborted) setCatalogNotice((current) => current ?? STRINGS.works.hostedWorkspace.liveWorkStatusStale)
    }
    return []
  }, [lifetime, select, setCatalogNotice])

  useEffect(() => {
    void refreshWorks()
  }, [refreshWorks])

  return { works, setWorks, refreshWorks }
}
