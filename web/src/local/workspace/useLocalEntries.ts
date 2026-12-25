import { useMemo } from 'react'

import { entryState, useActivity } from '../../features/frame/activity'
import { type EntryGroup, groupByTime } from '../../features/frame/conversationEntry'
import { shortFolders } from '../../features/navigation/folderNames'
import type { SessionEntry } from '../../features/sessions/sessionEntry'
import { STRINGS } from '../../strings'
import type { Summary } from '../api'
import type { LocalAttentionItem } from './useLocalAttention'

export function useLocalEntries(
  sessions: Summary[] | null,
  activeIds: ReadonlySet<string>,
  attention: readonly LocalAttentionItem[],
) {
  const working = useActivity((state) => state.working)
  const unread = useActivity((state) => state.unread)
  const entries = useMemo<SessionEntry[]>(() => {
    const waiting = new Set(attention.map(({ id }) => id))
    const shortFolder = shortFolders((sessions ?? []).map(({ cwd }) => cwd))
    return (sessions ?? []).map((session) => ({
      id: session.id,
      kind: 'session',
      title: session.title ?? STRINGS.works.localWorkspace.untitled,
      detail: shortFolder(session.cwd),
      folder: session.cwd,
      harness: session.harness,
      changedAt: session.last_activity_ms ?? session.created_at_ms,
      route: { page: 'session', id: session.id },
      state: entryState({ working, unread }, session.id, waiting.has(session.id)),
      online: activeIds.has(session.id),
    }))
  }, [sessions, activeIds, attention, working, unread])

  const groups = useMemo<EntryGroup[] | null>(() => {
    if (sessions === null) return null
    const waiting = entries.filter(({ state }) => state === 'waiting')
    return [
      ...(waiting.length === 0 ? [] : [{ label: STRINGS.frame.groups.waiting, entries: waiting }]),
      ...groupByTime(
        entries.filter(({ state }) => state !== 'waiting'),
        Date.now(),
      ),
    ]
  }, [sessions, entries])

  return { entries, groups }
}
