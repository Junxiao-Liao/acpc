import { useEffect } from 'react'

import { useActivity } from './activity'

export function useReportedActivity(id: string, working: boolean): void {
  const setWorking = useActivity((state) => state.setWorking)
  const setUnread = useActivity((state) => state.setUnread)
  useEffect(() => setUnread(id, false), [id, setUnread])
  useEffect(() => {
    setWorking(id, working)
    return () => setWorking(id, false)
  }, [id, working, setWorking])
}
