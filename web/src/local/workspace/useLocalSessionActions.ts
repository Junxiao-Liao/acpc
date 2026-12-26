import { useCallback, useState } from 'react'

import type { ShowMessage } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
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
  report: ShowMessage
}) {
  const [busy, setBusy] = useState(false)
  const tell = useProblem(report)

  const resume = useCallback(
    async (id: string): Promise<boolean> => {
      if (api === undefined || busy) return false
      setBusy(true)
      tell(null)
      try {
        requireSuccess(await api.resume(id))
        markActive(id, true)
        return true
      } catch (error) {
        tell(errorMessage(error, STRINGS.errors.local.resumeSession))
        return false
      } finally {
        setBusy(false)
      }
    },
    [api, busy, markActive, tell],
  )

  const release = useCallback(
    async (id: string): Promise<void> => {
      if (api === undefined || busy) return
      setBusy(true)
      tell(null)
      try {
        requireSuccess(await api.release(id))
        markActive(id, false)
        await refresh()
      } catch (error) {
        tell(errorMessage(error, STRINGS.errors.local.stopSession))
      } finally {
        setBusy(false)
      }
    },
    [api, busy, markActive, refresh, tell],
  )

  return { busy, resume, release }
}
