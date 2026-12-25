import { useCallback, useEffect, useMemo } from 'react'

import type { Route } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import { fetchSecretStatus } from '../catalog/api'
import type { Chat, Conversation, RemoteWorkSummary } from '../types'
import { conversationRoute, workConversation } from './conversationRoutes'

export type RoutedConversation =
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
): RoutedConversation {
  const { chats, works, secret, setSecret } = known
  const active = useHosted((state) => state.active)
  const remember = useHosted((state) => state.select)
  const found = useMemo(
    () => knownConversation(route, { chats, works, secret }),
    [route, chats, works, secret],
  )
  const routed = useMemo(() => {
    if (found !== null) return open(found)
    const remembered = active !== null && 'id' in route && active.id === route.id
    return remembered ? open(active) : unknownConversation(route, { chats, works, secret })
  }, [found, route, active, chats, works, secret])

  const conversation = routed.state === 'open' ? routed.conversation : null
  useEffect(() => {
    if (useHosted.getState().active !== conversation) remember(conversation)
  }, [conversation, remember])

  const unknownSecret = route.page === 'temporary' && routed.state === 'loading' ? route.id : null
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
        if (!controller.signal.aborted) goTo({ page: 'new' }, { replace: true })
      },
    )
    return () => controller.abort()
  }, [unknownSecret, setSecret])

  return routed
}
