import { useCallback, useEffect, useMemo } from 'react'

import type { LoadProblemProps } from '../../interface/feedback/LoadProblem'
import { useToast } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'

type List = { loaded: boolean; failed: boolean; reload: () => Promise<unknown> }

const isMissing = ({ loaded, failed }: List): boolean => !loaded && failed

export function useListOutage(
  chats: List,
  sessions: List,
): { chats?: LoadProblemProps; projects?: LoadProblemProps; sessions?: LoadProblemProps } {
  const toast = useToast()
  const { reload: reloadChats } = chats
  const { reload: reloadSessions } = sessions
  const retry = useCallback(() => {
    void reloadChats()
    void reloadSessions()
  }, [reloadChats, reloadSessions])
  const chatsMissing = isMissing(chats)
  const sessionsMissing = isMissing(sessions)
  const failing = chats.failed || sessions.failed
  const outdated = failing && !chatsMissing && !sessionsMissing
  useEffect(() => {
    if (outdated) toast(STRINGS.errors.hosted.listsOutdated)
  }, [outdated, toast])
  return useMemo(() => {
    const { catalogLoadFailed, projectsLoadFailed, sessionsLoadFailed } = STRINGS.errors.hosted
    return {
      ...(chatsMissing && {
        chats: { text: catalogLoadFailed, retry },
        projects: { text: projectsLoadFailed, retry },
      }),
      ...(sessionsMissing && { sessions: { text: sessionsLoadFailed, retry } }),
    }
  }, [chatsMissing, sessionsMissing, retry])
}
