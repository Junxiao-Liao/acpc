import { useCallback, useMemo, useState } from 'react'

import type { Summary } from '../api'

const TITLE_CHARACTERS = 80

const titleFrom = (message: string): string | undefined => {
  const [firstLine] = message.split('\n', 1)
  return [...firstLine.trim()].slice(0, TITLE_CHARACTERS).join('') || undefined
}

export function useStartedTitles(sessions: Summary[] | null) {
  const [titles, setTitles] = useState<ReadonlyMap<string, string | undefined>>(new Map())
  const nameStarted = useCallback(
    (id: string, firstMessage: string) =>
      setTitles((known) => new Map(known).set(id, titleFrom(firstMessage))),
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
