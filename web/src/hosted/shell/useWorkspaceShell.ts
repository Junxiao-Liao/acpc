import { useEffect, useRef, useState } from 'react'

import type { Route } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { useToast } from '../../interface/overlays/Toast'
import { useHosted } from '../auth/store'
import { useCatalog } from '../catalog/useCatalog'
import { useAttention } from '../conversation/useAttention'
import { conversationRoute } from './conversationRoutes'
import { useLeaveConversation } from './useLeaveConversation'
import { useListOutage } from './useListOutage'
import { useOpenConversation, useRoutedConversation } from './useRoutedConversation'
import { useWorkspaceAttention } from './useWorkspaceAttention'
import { useWorkspaceConversationActions } from './useWorkspaceConversationActions'
import { useWorkspaceEntries } from './useWorkspaceEntries'
import { useWorkspaceLiveUpdates } from './useWorkspaceLiveUpdates'
import { useWorkspacePush } from './useWorkspacePush'
import { useWorkspaceSecretLifecycle } from './useWorkspaceSecretLifecycle'
import { useWorkspaceWorks } from './useWorkspaceWorks'

function useStartOfTemporaryChat(route: Route, secretId: string | null, start: () => void) {
  const starting = useRef(false)
  useEffect(() => {
    if (route.page !== 'newTemporary') {
      starting.current = false
      return
    }
    if (secretId !== null) {
      goTo(conversationRoute({ kind: 'secret', id: secretId }), { replace: true })
      return
    }
    if (starting.current) return
    starting.current = true
    start()
  })
}

export function useWorkspaceShell(route: Route) {
  const identity = useHosted((state) => state.identity)
  const setIdentity = useHosted((state) => state.setIdentity)
  const openConversation = useOpenConversation()
  const toast = useToast()
  const catalog = useCatalog(setIdentity)
  const { chats, projects, catalogNotice, setCatalogNotice, lifetime } = catalog
  const attentionApi = useAttention()
  const [pending, setPending] = useState(false)
  const pendingRef = useRef(false)

  useEffect(() => {
    if (catalogNotice === null) return
    toast(catalogNotice)
    setCatalogNotice(null)
  }, [catalogNotice, setCatalogNotice, toast])

  const beginPending = (): boolean => {
    if (pendingRef.current) return false
    pendingRef.current = true
    setPending(true)
    return true
  }
  const endPending = () => {
    pendingRef.current = false
    setPending(false)
  }

  const { works, setWorks, worksFailed, refreshWorks } = useWorkspaceWorks(lifetime)
  const problems = useListOutage(
    { loaded: chats !== null, failed: catalog.failed, reload: catalog.reload },
    { loaded: works !== null, failed: worksFailed, reload: refreshWorks },
  )
  useWorkspaceLiveUpdates(refreshWorks, attentionApi.refresh)
  const push = useWorkspacePush({ lifetime, beginPending, endPending, setCatalogNotice })
  const { secret, setSecret, conversationClosed } = useWorkspaceSecretLifecycle({
    email: identity?.email,
    setWorks,
  })
  const { signOut, startSecret, startHostedWork } = useWorkspaceConversationActions({
    identity,
    lifetime,
    setIdentity,
    setCatalogNotice,
    secret,
    setSecret,
    beginPending,
    endPending,
    refreshWorks,
  })
  useStartOfTemporaryChat(route, secret?.id ?? null, () => void startSecret())

  const routed = useRoutedConversation(route, { chats, works, secret, setSecret })
  const attention = useWorkspaceAttention({
    lifetime,
    attentionApi,
    chats,
    works,
    refreshWorks,
    openConversation,
    setSecret,
    setCatalogNotice,
  })
  const leaveConversation = useLeaveConversation({
    lifetime,
    setIdentity,
    conversationClosed: (id) => {
      catalog.forgetChat(id)
      conversationClosed(id)
    },
  })
  const { entries, groups } = useWorkspaceEntries({
    chats,
    projects,
    works,
    secret,
    attention: attentionApi.items,
  })

  return {
    identity,
    routed: routed.shown,
    missingConversation: routed.setMissing,
    catalog,
    problems,
    works,
    pending,
    push,
    attention,
    attentionItems: attentionApi.items,
    entries,
    groups,
    openConversation,
    conversationClosed,
    leaveConversation,
    signOut,
    startHostedWork,
  }
}

export type WorkspaceShell = ReturnType<typeof useWorkspaceShell>
