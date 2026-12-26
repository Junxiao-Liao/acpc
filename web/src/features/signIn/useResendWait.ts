import { useCallback, useEffect, useState } from 'react'

export function useResendWait(): [number, (seconds: number) => void] {
  const [endsAt, setEndsAt] = useState(0)
  const [now, setNow] = useState(0)
  const seconds = Math.max(0, Math.ceil((endsAt - now) / 1000))
  useEffect(() => {
    if (now >= endsAt) return
    const timer = window.setTimeout(() => setNow(Date.now()), 1000)
    return () => window.clearTimeout(timer)
  }, [now, endsAt])
  const start = useCallback((wait: number) => {
    const started = Date.now()
    setNow(started)
    setEndsAt(started + wait * 1000)
  }, [])
  return [seconds, start]
}
