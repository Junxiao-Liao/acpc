import { useCallback, useEffect, useState } from 'react'

const WAIT_SECONDS = 60

export function useResendWait(): [number, () => void] {
  const [seconds, setSeconds] = useState(0)
  useEffect(() => {
    if (seconds === 0) return
    const timer = window.setTimeout(() => setSeconds(seconds - 1), 1000)
    return () => window.clearTimeout(timer)
  }, [seconds])
  return [seconds, useCallback(() => setSeconds(WAIT_SECONDS), [])]
}
