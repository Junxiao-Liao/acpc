import { useCallback, useState } from 'react'

import { draftKey, returnToDraft } from '../../features/conversation/useDraft'
import type { ShowMessage } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import type { Continued, LocalApi } from '../api'
import { errorMessage, requireSuccess } from '../api'

const OF_ANOTHER_FOLDER = 421

async function continueSession(api: LocalApi, id: string): Promise<Continued> {
  const reply = await api.resume(id)
  if (reply.status !== OF_ANOTHER_FOLDER || api.openSessionFolder === undefined) {
    const { data } = requireSuccess(reply)
    returnToDraft(draftKey('local', 'session', id), data?.unsent_messages ?? [])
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
  report: ShowMessage
}) {
  const [busy, setBusy] = useState(false)
  const tell = useProblem(report)

  const resume = useCallback(
    async (id: string): Promise<Continued> => {
      if (api === undefined || busy) return 'failed'
      setBusy(true)
      tell(null)
      try {
        const continued = await continueSession(api, id)
        if (continued === 'here') markActive(id, true)
        return continued
      } catch (error) {
        tell(errorMessage(error, STRINGS.errors.local.resumeSession))
        return 'failed'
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
