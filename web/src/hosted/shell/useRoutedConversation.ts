import { useCallback, useEffect, useMemo, useState } from 'react'

import type { Route } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import { fetchSecretStatus } from '../catalog/api'
import type { Chat, Conversation, RemoteWorkSummary } from '../types'
import { conversationRoute, workConversation } from './conversationRoutes'

type RoutedConversation =
  { state: 'none' | 'loading' | 'missing' } | { state: 'open'; conversation: Conversation }

type Known = {
  chats: Chat[] | null
  works: RemoteWorkSummary[] | null
  secret: Conversation | null
}

const open = (conversation: Conversation): RoutedConversation => ({ state: 'open', conversation })

function knownConversation(route: Route, { chats, works, secret }: Known): Conversation | null {
  if (route.page === 'chat') {
    const chat = chats?.find(({ id }) => id === route.id)
    return chat === undefined ? null : { kind: 'cloud', id: chat.id, title: chat.title }
  }
  if (route.page === 'session') {
    const work = works?.find(({ id }) => id === route.id)
    return work === undefined ? null : workConversation(work)
  }
  return route.page === 'temporary' && secret?.id === route.id ? secret : null
}

function unknownConversation(route: Route, { chats, works }: Known): RoutedConversation {
  if (route.page === 'chat') {
    const title = chats === null ? '' : STRINGS.works.hostedWorkspace.savedChat
    return open({ kind: 'cloud', id: route.id, title })
  }
  if (route.page === 'session') return { state: works === null ? 'loading' : 'missing' }
  return { state: route.page === 'temporary' ? 'loading' : 'none' }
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
  known: Known & { setSecret: (secret: Conversation) => void },
): { shown: RoutedConversation; setMissing: (id: string) => void } {
  const { chats, works, secret, setSecret } = known
  const [missing, setMissing] = useState<string | null>(null)
  const active = useHosted((state) => state.active)
  const remember = useHosted((state) => state.select)
  const found = useMemo(
    () => knownConversation(route, { chats, works, secret }),
    [route, chats, works, secret],
  )
  const shown = useMemo<RoutedConversation>(() => {
    const gone = 'id' in route && route.id === missing
    if (gone && route.page === 'chat') return { state: 'missing' }
    if (found !== null) return open(found)
    const remembered = active !== null && 'id' in route && active.id === route.id
    if (remembered) return open(active)
    return gone ? { state: 'missing' } : unknownConversation(route, { chats, works, secret })
  }, [found, route, missing, active, chats, works, secret])

  const conversation = shown.state === 'open' ? shown.conversation : null
  useEffect(() => {
    if (useHosted.getState().active !== conversation) remember(conversation)
  }, [conversation, remember])

  const unknownSecret = route.page === 'temporary' && shown.state === 'loading' ? route.id : null
  useEffect(() => {
    if (unknownSecret === null) return
    const controller = new AbortController()
    void fetchSecretStatus(unknownSecret, controller.signal).then(
      (status) => {
        if (controller.signal.aborted) return
        setSecret({
          kind: 'secret',
          id: unknownSecret,
          title: STRINGS.frame.temporary,
          expires_at_ms: status.expires_at_ms,
        })
      },
      () => {
        if (!controller.signal.aborted) setMissing(unknownSecret)
      },
    )
    return () => controller.abort()
  }, [unknownSecret, setSecret])

  return { shown, setMissing }
}
