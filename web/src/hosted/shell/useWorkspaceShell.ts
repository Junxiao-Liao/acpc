import { useCallback, useEffect, useRef, useState } from 'react'

import type { Route } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { useToast } from '../../interface/overlays/Toast'
import { useHosted } from '../auth/store'
import { useCatalog } from '../catalog/useCatalog'
import { useAttention } from '../conversation/useAttention'
import type { SecretSummary } from '../types'
import { conversationRoute } from './conversationRoutes'
import { useLeaveConversation } from './useLeaveConversation'
import { useListOutage } from './useListOutage'
import { useOpenConversation, useRoutedConversation } from './useRoutedConversation'
import { useWorkspaceAttention } from './useWorkspaceAttention'
import { useWorkspaceConversationActions } from './useWorkspaceConversationActions'
import { useWorkspaceEntries } from './useWorkspaceEntries'
import { useWorkspaceLiveUpdates } from './useWorkspaceLiveUpdates'
import { useWorkspacePush } from './useWorkspacePush'
import { useWorkspaceSecrets } from './useWorkspaceSecrets'
import { useWorkspaceWorks } from './useWorkspaceWorks'

function useStartOfTemporaryChat(route: Route, secrets: SecretSummary[] | null, start: () => void) {
  const starting = useRef(false)
  useEffect(() => {
    if (route.page !== 'newTemporary') {
      starting.current = false
      return
    }
    if (starting.current || secrets === null) return
    const unused = secrets.find(({ title }) => title === null)
    if (unused !== undefined) {
      goTo(conversationRoute({ kind: 'secret', id: unused.id }), { replace: true })
      return
    }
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
  const { chats, projects, setCatalogNotice, lifetime } = catalog
  const attentionApi = useAttention()
  const [pending, setPending] = useState(false)
  const pendingRef = useRef(false)

  const beginPending = (): boolean => {
    if (pendingRef.current) return false
    pendingRef.current = true
    setCatalogNotice(null)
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
  const push = useWorkspacePush({ lifetime, beginPending, endPending, toast, setCatalogNotice })
  const { secrets, addSecret, refreshSecrets, forgetConversation, conversationClosed } =
    useWorkspaceSecrets({ email: identity?.email, lifetime, setWorks })
  useWorkspaceLiveUpdates(refreshWorks, refreshSecrets, attentionApi.refresh)
  const { signOut, startSecret, startHostedWork } = useWorkspaceConversationActions({
    identity,
    lifetime,
    setIdentity,
    setCatalogNotice,
    addSecret,
    beginPending,
    endPending,
    refreshWorks,
  })
  useStartOfTemporaryChat(route, secrets, () => void startSecret())

  const { shown, setMissing } = useRoutedConversation(route, { chats, works, secrets })
  const missingConversation = useCallback(
    (id: string) => {
      forgetConversation(id)
      setMissing(id)
    },
    [forgetConversation, setMissing],
  )
  const attention = useWorkspaceAttention({
    lifetime,
    attentionApi,
    chats,
    works,
    secrets,
    refreshWorks,
    openConversation,
    toast,
    setCatalogNotice,
  })
  const leaveConversation = useLeaveConversation({
    lifetime,
    setIdentity,
    conversationClosed,
    hideChat: catalog.hideChat,
    showChatAgain: catalog.showChatAgain,
  })
  const { entries, groups } = useWorkspaceEntries({
    chats,
    listedChats: catalog.listedChats,
    projects,
    works,
    secrets,
    attention: attentionApi.items,
  })

  return {
    identity,
    routed: shown,
    missingConversation,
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
