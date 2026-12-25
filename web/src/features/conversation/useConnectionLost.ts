import { useEffect, useState } from 'react'

const SHORT_BREAK_MS = 1500

export function useConnectionLost(reconnecting: boolean): boolean {
  const [lost, setLost] = useState(false)
  useEffect(() => {
    if (!reconnecting) {
      setLost(false)
      return
    }
    const timer = setTimeout(() => setLost(true), SHORT_BREAK_MS)
    return () => clearTimeout(timer)
  }, [reconnecting])
  return lost && reconnecting
}
