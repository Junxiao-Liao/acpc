import { useRef, useState } from 'react'

import { useAttention } from './conversation/useAttention'
import { useHosted } from './auth/store'
import type { Project } from './types'
import { useCatalog } from './catalog/useCatalog'
import { useWorkspaceAttention } from './useWorkspaceAttention'
import { useWorkspaceWorks } from './shell/useWorkspaceWorks'
import { useWorkspaceLiveUpdates } from './shell/useWorkspaceLiveUpdates'
import { useWorkspacePush } from './shell/useWorkspacePush'
import { useWorkspaceSecretLifecycle } from './shell/useWorkspaceSecretLifecycle'
import { useWorkspaceProjectActions } from './shell/useWorkspaceProjectActions'
import { useWorkspaceConversationActions } from './shell/useWorkspaceConversationActions'

function initiallyCollapsed(): boolean {
  return typeof window.matchMedia === 'function' && window.matchMedia('(max-width: 850px)').matches
}

export function useWorkspaceShell() {
  const active = useHosted((state) => state.active)
  const identity = useHosted((state) => state.identity)
  const select = useHosted((state) => state.select)
  const setIdentity = useHosted((state) => state.setIdentity)
  const catalog = useCatalog(setIdentity)
  const {
    chats,
    setCatalogNotice,
    reload,
    lifetime,
  } = catalog
  const attentionApi = useAttention()
  const [panel, setPanel] = useState<'project' | null>(null)
  const [projectHarness, setProjectHarness] = useState('')
  const [projectModel, setProjectModel] = useState('')
  const [inspectingProject, setInspectingProject] = useState<Project | null>(null)
  const [collapsed, setCollapsed] = useState(initiallyCollapsed)
  const [pending, setPending] = useState(false)
  const pendingRef = useRef(false)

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

  const { works, setWorks, refreshWorks } = useWorkspaceWorks({ lifetime, select, setCatalogNotice })
  useWorkspaceLiveUpdates(refreshWorks, attentionApi.refresh)
  const { pushAvailable, pushEnabled, togglePush } = useWorkspacePush({
    lifetime,
    beginPending,
    endPending,
    setCatalogNotice,
  })
  const { secret, setSecret, conversationClosed } = useWorkspaceSecretLifecycle({
    email: identity?.email,
    select,
    setWorks,
  })
  const { submitProject } = useWorkspaceProjectActions({
    lifetime,
    setIdentity,
    setCatalogNotice,
    reload,
    beginPending,
    endPending,
    projectHarness,
    projectModel,
    setPanel,
    setProjectHarness,
    setProjectModel,
  })
  const { signingOut, signOut, startSecret, startHostedWork } = useWorkspaceConversationActions({
    identity,
    lifetime,
    setIdentity,
    setCatalogNotice,
    select,
    secret,
    setSecret,
    beginPending,
    endPending,
    refreshWorks,
  })

  const attention = useWorkspaceAttention({
    lifetime,
    attentionApi,
    chats,
    works,
    secret,
    refreshWorks,
    select,
    setSecret,
    setCatalogNotice,
  })

  return {
    active,
    identity,
    select,
    catalog,
    attentionApi,
    works,
    panel,
    setPanel,
    projectHarness,
    setProjectHarness,
    projectModel,
    setProjectModel,
    inspectingProject,
    setInspectingProject,
    secret,
    collapsed,
    setCollapsed,
    signingOut,
    pending,
    pushAvailable,
    pushEnabled,
    attention,
    conversationClosed,
    signOut,
    submitProject,
    startSecret,
    startHostedWork,
    togglePush,
  }
}
