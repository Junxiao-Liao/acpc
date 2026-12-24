import type { Dispatch, RefObject, SetStateAction } from 'react'
import { useCallback, useEffect, useState } from 'react'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import { listWorks } from '../catalog/api'
import type { Conversation, RemoteWorkSummary } from '../types'

type WorkspaceWorksOptions = {
  lifetime: RefObject<AbortController | null>
  select: (active: Conversation | null) => void
  setCatalogNotice: Dispatch<SetStateAction<string | null>>
}

function syncActiveWork(
  items: readonly RemoteWorkSummary[],
  select: (active: Conversation | null) => void,
) {
  const current = useHosted.getState().active
  if (current?.kind !== 'work') return
  const updated = items.find((item) => item.id === current.id)
  if (updated !== undefined && updated.controls !== current.controls) {
    select({
      ...current,
      controls: updated.controls,
      harness: updated.harness,
      cwd: updated.cwd,
      title: updated.title,
    })
  }
}

export function useWorkspaceWorks({ lifetime, select, setCatalogNotice }: WorkspaceWorksOptions) {
  const [works, setWorks] = useState<RemoteWorkSummary[]>([])
  const refreshWorks = useCallback(async (): Promise<RemoteWorkSummary[]> => {
    const signal = lifetime.current?.signal
    try {
      const items = await listWorks(signal)
      if (!signal?.aborted && Array.isArray(items)) {
        setWorks(items)
        syncActiveWork(items, select)
        return items
      }
    } catch {
      if (!signal?.aborted)
        setCatalogNotice((current) => current ?? STRINGS.works.hostedWorkspace.liveWorkStatusStale)
    }
    return []
  }, [lifetime, select, setCatalogNotice])

  useEffect(() => {
    void refreshWorks()
  }, [refreshWorks])

  return { works, setWorks, refreshWorks }
}
