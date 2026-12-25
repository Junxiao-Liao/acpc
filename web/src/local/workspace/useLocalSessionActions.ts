import { useCallback, useState } from 'react'

import { STRINGS } from '../../strings'
import type { LocalApi } from '../api'
import { errorMessage, requireSuccess } from '../api'

export function useLocalSessionActions({
  api,
  markActive,
  refresh,
  report,
}: {
  api: LocalApi | undefined
  markActive: (id: string, active: boolean) => void
  refresh: () => Promise<void>
  report: (message: string) => void
}) {
  const [busy, setBusy] = useState(false)

  const resume = useCallback(
    async (id: string): Promise<boolean> => {
      if (api === undefined || busy) return false
      setBusy(true)
      try {
        requireSuccess(await api.resume(id))
        markActive(id, true)
        return true
      } catch (error) {
        report(errorMessage(error, STRINGS.errors.local.resumeSession))
        return false
      } finally {
        setBusy(false)
      }
    },
    [api, busy, markActive, report],
  )

  const release = useCallback(
    async (id: string): Promise<void> => {
      if (api === undefined || busy) return
      setBusy(true)
      try {
        requireSuccess(await api.release(id))
        markActive(id, false)
        await refresh()
      } catch (error) {
        report(errorMessage(error, STRINGS.errors.local.stopSession))
      } finally {
        setBusy(false)
      }
    },
    [api, busy, markActive, refresh, report],
  )

  return { busy, resume, release }
}
