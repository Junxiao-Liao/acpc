import { useEffect } from 'react'

const QUIET_MOMENT_MS = 1200

export function usePreload(load: () => Promise<unknown>): void {
  useEffect(() => {
    const timer = window.setTimeout(() => void load().catch(() => {}), QUIET_MOMENT_MS)
    return () => window.clearTimeout(timer)
  }, [load])
}
