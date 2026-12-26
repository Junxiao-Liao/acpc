import { useCallback, useMemo, useState } from 'react'

import { titleOfMessage } from '../../features/home/firstMessage'
import type { Summary } from '../api'

export function useStartedTitles(sessions: Summary[] | null) {
  const [titles, setTitles] = useState<ReadonlyMap<string, string>>(new Map())
  const nameStarted = useCallback(
    (id: string, firstMessage: string) =>
      setTitles((known) => new Map(known).set(id, titleOfMessage(firstMessage))),
    [],
  )
  const named = useMemo(
    () =>
      sessions?.map((session) => ({
        ...session,
        title: session.title ?? titles.get(session.id),
      })) ?? null,
    [sessions, titles],
  )
  return { sessions: named, nameStarted }
}
