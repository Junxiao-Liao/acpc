import { useEffect } from 'react'

import { subscribeLiveChanges } from '../liveChanges'

export function useWorkspaceLiveUpdates(
  refreshWorks: () => Promise<unknown>,
  refreshAttention: () => Promise<unknown>,
) {
  useEffect(() => {
    const unsubscribe = subscribeLiveChanges((event) => {
      if (event === 'error') return
      void refreshWorks()
      void refreshAttention()
    })
    const visible = () => {
      if (document.visibilityState === 'visible') {
        void refreshWorks()
        void refreshAttention()
      }
    }
    document.addEventListener('visibilitychange', visible)
    return () => {
      unsubscribe()
      document.removeEventListener('visibilitychange', visible)
    }
  }, [refreshWorks, refreshAttention])
}
