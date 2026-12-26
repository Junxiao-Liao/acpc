import { useCallback, useEffect, useMemo, useState } from 'react'

import type { Route } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import type { Chat, Conversation, RemoteWorkSummary, SecretSummary } from '../types'
import { conversationRoute, secretConversation, workConversation } from './conversationRoutes'

type RoutedConversation =
  { state: 'none' | 'loading' | 'missing' } | { state: 'open'; conversation: Conversation }

type Known = {
  chats: Chat[] | null
  works: RemoteWorkSummary[] | null
  secrets: SecretSummary[] | null
}

const open = (conversation: Conversation): RoutedConversation => ({ state: 'open', conversation })

function knownConversation(route: Route, { chats, works, secrets }: Known): Conversation | null {
  if (route.page === 'chat') {
    const chat = chats?.find(({ id }) => id === route.id)
    return chat === undefined ? null : { kind: 'cloud', id: chat.id, title: chat.title }
  }
  if (route.page === 'session') {
    const work = works?.find(({ id }) => id === route.id)
    return work === undefined ? null : workConversation(work)
  }
  if (route.page !== 'temporary') return null
  const secret = secrets?.find(({ id }) => id === route.id)
  return secret === undefined ? null : secretConversation(secret)
}

function unknownConversation(route: Route, { chats, works, secrets }: Known): RoutedConversation {
  if (route.page === 'chat') {
    const title = chats === null ? '' : STRINGS.works.hostedWorkspace.savedChat
    return open({ kind: 'cloud', id: route.id, title })
  }
  if (route.page === 'session') return { state: works === null ? 'loading' : 'missing' }
  if (route.page === 'temporary') return { state: secrets === null ? 'loading' : 'missing' }
  return { state: 'none' }
}

export function useOpenConversation() {
  const remember = useHosted((state) => state.select)
  return useCallback(
    (conversation: Conversation, options?: { replace?: boolean }) => {
      remember(conversation)
      goTo(conversationRoute(conversation), options)
    },
    [remember],
  )
}

export function useRoutedConversation(
  route: Route,
  { chats, works, secrets }: Known,
): { shown: RoutedConversation; setMissing: (id: string) => void } {
  const [missing, setMissing] = useState<string | null>(null)
  const active = useHosted((state) => state.active)
  const remember = useHosted((state) => state.select)
  const found = useMemo(
    () => knownConversation(route, { chats, works, secrets }),
    [route, chats, works, secrets],
  )
  const shown = useMemo<RoutedConversation>(() => {
    const gone = 'id' in route && route.id === missing
    if (gone && route.page === 'chat') return { state: 'missing' }
    if (found !== null) return open(found)
    const remembered = active !== null && 'id' in route && active.id === route.id
    if (remembered) return open(active)
    return gone ? { state: 'missing' } : unknownConversation(route, { chats, works, secrets })
  }, [found, route, missing, active, chats, works, secrets])

  const conversation = shown.state === 'open' ? shown.conversation : null
  useEffect(() => {
    if (useHosted.getState().active !== conversation) remember(conversation)
  }, [conversation, remember])

  return { shown, setMissing }
}
