import { useMemo } from 'react'

import { entryState, useActivity } from '../../features/frame/activity'
import type { ConversationEntry, EntryGroup } from '../../features/frame/conversationEntry'
import { groupByTime } from '../../features/frame/conversationEntry'
import { shortFolders } from '../../features/navigation/folderNames'
import { STRINGS } from '../../strings'
import type { AttentionItem, Chat, Project, RemoteWorkSummary, SecretSummary } from '../types'
import { conversationRoute, secretConversation } from './conversationRoutes'

type EntrySources = {
  chats: Chat[] | null
  projects: Project[] | null
  works: RemoteWorkSummary[] | null
  secrets: SecretSummary[] | null
  attention: readonly AttentionItem[]
}

function plainEntries({ chats, projects, works, secrets }: EntrySources): ConversationEntry[] {
  const shortFolder = shortFolders((works ?? []).map(({ cwd }) => cwd))
  const projectTitles = new Map((projects ?? []).map(({ id, title }) => [id, title]))
  return [
    ...(secrets ?? []).map(secretConversation).map((secret) => ({
      id: secret.id,
      kind: 'temporary' as const,
      title: secret.title,
      changedAt: Date.now(),
      route: conversationRoute(secret),
    })),
    ...(works ?? []).map((work) => ({
      id: work.id,
      kind: 'session' as const,
      title: work.title,
      detail: shortFolder(work.cwd),
      folder: work.cwd,
      changedAt: Math.max(work.created_at_ms, work.last_activity_ms ?? 0),
      route: conversationRoute({ kind: 'work', id: work.id }),
      online: work.active,
    })),
    ...(chats ?? []).map((chat) => ({
      id: chat.id,
      kind: 'chat' as const,
      title: chat.title,
      detail: chat.project_id === null ? undefined : projectTitles.get(chat.project_id),
      changedAt: chat.created_at_ms,
      route: conversationRoute({ kind: 'cloud', id: chat.id }),
    })),
  ]
}

const ENTRY_KINDS = { cloud: 'chat', secret: 'temporary', work: 'session' } as const

const UNLISTED_TITLES = {
  cloud: STRINGS.works.hostedWorkspace.savedChat,
  secret: STRINGS.frame.temporary,
  work: STRINGS.frame.session,
}

function unlistedEntries(
  attention: readonly AttentionItem[],
  listed: readonly ConversationEntry[],
): ConversationEntry[] {
  const known = new Set(listed.map(({ id }) => id))
  const missing = new Map(
    attention.filter(({ id }) => !known.has(id)).map((item) => [item.id, item.kind]),
  )
  return [...missing].map(([id, kind]) => ({
    id,
    kind: ENTRY_KINDS[kind],
    title: UNLISTED_TITLES[kind],
    changedAt: Date.now(),
    route: conversationRoute({ kind, id }),
  }))
}

export function useWorkspaceEntries(sources: EntrySources & { listedChats: number }) {
  const { chats, listedChats, projects, works, secrets, attention } = sources
  const working = useActivity((state) => state.working)
  const unread = useActivity((state) => state.unread)
  const entries = useMemo(() => {
    const waiting = new Set(attention.map(({ id }) => id))
    const busy = new Set([
      ...working,
      ...(works ?? []).filter((work) => work.active && work.working === true).map(({ id }) => id),
    ])
    const listed = plainEntries({ chats, projects, works, secrets, attention })
    return [...unlistedEntries(attention, listed), ...listed].map((entry) => ({
      ...entry,
      state: entryState({ working: busy, unread }, entry.id, waiting.has(entry.id)),
    }))
  }, [chats, projects, works, secrets, attention, working, unread])

  const groups = useMemo<EntryGroup[] | null>(() => {
    if (chats === null && works === null) return null
    const waiting = entries.filter(({ state }) => state === 'waiting')
    const listedBackTo = chats?.[listedChats - 1]?.created_at_ms ?? 0
    return [
      ...(waiting.length === 0 ? [] : [{ label: STRINGS.frame.groups.waiting, entries: waiting }]),
      ...groupByTime(
        entries.filter(
          ({ kind, state, changedAt }) =>
            state !== 'waiting' && (kind !== 'chat' || changedAt >= listedBackTo),
        ),
        Date.now(),
      ),
    ]
  }, [chats, listedChats, works, entries])

  return { entries, groups }
}
