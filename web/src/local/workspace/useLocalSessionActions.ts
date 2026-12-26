import { useCallback, useState } from 'react'

import { STRINGS } from '../../strings'
import type { Continued, LocalApi } from '../api'
import { errorMessage, requireSuccess } from '../api'

const OF_ANOTHER_FOLDER = 421

async function continueSession(api: LocalApi, id: string): Promise<Continued> {
  const reply = await api.resume(id)
  if (reply.status !== OF_ANOTHER_FOLDER || api.openSessionFolder === undefined) {
    requireSuccess(reply)
    return 'here'
  }
  const problem = await api.openSessionFolder(id)
  if (problem !== null) throw new Error(problem)
  return 'in-its-folder'
}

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
    async (id: string): Promise<Continued> => {
      if (api === undefined || busy) return 'failed'
      setBusy(true)
      try {
        const continued = await continueSession(api, id)
        if (continued === 'here') markActive(id, true)
        return continued
      } catch (error) {
        report(errorMessage(error, STRINGS.errors.local.resumeSession))
        return 'failed'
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
