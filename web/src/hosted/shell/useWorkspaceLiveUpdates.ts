import { useEffect } from 'react'

import { subscribeLiveChanges } from '../liveChanges'

export function useWorkspaceLiveUpdates(
  refreshWorks: () => Promise<unknown>,
  refreshSecrets: () => Promise<unknown>,
  refreshAttention: () => Promise<unknown>,
) {
  useEffect(() => {
    const refresh = () => {
      void refreshWorks()
      void refreshSecrets()
      void refreshAttention()
    }
    const unsubscribe = subscribeLiveChanges((event) => {
      if (event !== 'error') refresh()
    })
    const visible = () => {
      if (document.visibilityState === 'visible') refresh()
    }
    document.addEventListener('visibilitychange', visible)
    return () => {
      unsubscribe()
      document.removeEventListener('visibilitychange', visible)
    }
  }, [refreshWorks, refreshSecrets, refreshAttention])
}
