import { useCallback, useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import {
  createHostedWork,
  createProject,
  createSecret,
  fetchVapidKey,
  listWorks,
  logout,
  HostedError,
} from './catalog/api'
import { pushCapable, subscribePush, unsubscribePush } from './auth/push'
import { useAttention } from './conversation/useAttention'
import { useHosted } from './auth/store'
import type { Conversation as ConversationSelection, Project, RemoteWorkSummary } from './types'
import { useCatalog } from './catalog/useCatalog'
import { useWorkspaceAttention } from './useWorkspaceAttention'
import { subscribeLiveChanges } from './liveChanges'
import { draftKey, purgeDrafts } from '../features/conversation/useDraft'
import { STRINGS } from '../strings'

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
    projects,
    chats,
    catalogNotice,
    setCatalogNotice,
    reload,
    lifetime,
  } = catalog
  const attentionApi = useAttention()
  const [works, setWorks] = useState<RemoteWorkSummary[]>([])
  const [panel, setPanel] = useState<'project' | null>(null)
  const [projectHarness, setProjectHarness] = useState('')
  const [projectModel, setProjectModel] = useState('')
  const [inspectingProject, setInspectingProject] = useState<Project | null>(null)
  const [secret, setSecret] = useState<ConversationSelection | null>(null)
  const [collapsed, setCollapsed] = useState(initiallyCollapsed)
  const [signingOut, setSigningOut] = useState(false)
  const [pending, setPending] = useState(false)
  const [pushAvailable, setPushAvailable] = useState(false)
  const [pushEnabled, setPushEnabled] = useState(false)
  const pendingRef = useRef(false)

  const refreshWorks = useCallback(async (): Promise<RemoteWorkSummary[]> => {
    const signal = lifetime.current?.signal
    try {
      const items = await listWorks(signal)
      if (!signal?.aborted && Array.isArray(items)) {
        setWorks(items)
        const current = useHosted.getState().active
        if (current?.kind === 'work') {
          const updated = items.find((item) => item.id === current.id)
          if (updated !== undefined && updated.controls !== current.controls) {
            select({ ...current, controls: updated.controls, harness: updated.harness, cwd: updated.cwd, title: updated.title })
          }
        }
        return items
      }
    } catch {
      if (!signal?.aborted) setCatalogNotice((current) => current ?? STRINGS.works.hostedWorkspace.liveWorkStatusStale)
    }
    return []
  }, [lifetime, select, setCatalogNotice])

  useEffect(() => {
    void refreshWorks()
  }, [refreshWorks])

  useEffect(() => {
    const unsubscribe = subscribeLiveChanges((event) => {
      if (event === 'error') return
      void refreshWorks()
      void attentionApi.refresh()
    })
    const visible = () => {
      if (document.visibilityState === 'visible') {
        void refreshWorks()
        void attentionApi.refresh()
      }
    }
    document.addEventListener('visibilitychange', visible)
    return () => {
      unsubscribe()
      document.removeEventListener('visibilitychange', visible)
    }
  }, [refreshWorks, attentionApi.refresh])

  useEffect(() => {
    if (!pushCapable()) return
    const controller = new AbortController()
    void fetchVapidKey(controller.signal)
      .then(() => {
        if (!controller.signal.aborted) setPushAvailable(true)
      })
      .catch(() => {})
    return () => controller.abort()
  }, [])

  const conversationClosed = useCallback(
    (id: string) => {
      const current = useHosted.getState().active
      const wasSecret = secret?.id === id || (current?.id === id && current.kind === 'secret')
      if (wasSecret) purgeDrafts(draftKey(identity?.email ?? 'hosted', 'secret', id))
      setSecret((existing) => (existing?.id === id ? null : existing))
      setWorks((currentWorks) => currentWorks.filter((item) => item.id !== id))
      if (current !== null && current.id === id) select(null)
    },
    [identity?.email, secret?.id, select],
  )

  useEffect(() => {
    if (secret?.expires_at_ms === undefined) return
    const remaining = secret.expires_at_ms - Date.now()
    const expire = () => {
      purgeDrafts(draftKey(identity?.email ?? 'hosted', 'secret', secret.id))
      conversationClosed(secret.id)
    }
    if (remaining <= 0) {
      expire()
      return
    }
    const timer = window.setTimeout(expire, remaining + 100)
    return () => window.clearTimeout(timer)
  }, [conversationClosed, identity?.email, secret])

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

  const actionFailure = (error: unknown, fallback: string, signal: AbortSignal) => {
    if (signal.aborted) return
    if (error instanceof HostedError && error.status === 401) {
      setIdentity(null)
      return
    }
    if (error instanceof HostedError && error.status === 404) setCatalogNotice(STRINGS.works.hostedWorkspace.featureUnavailable)
    else setCatalogNotice(fallback)
  }

  const signOut = async () => {
    if (signingOut) return
    setSigningOut(true)
    const signal = lifetime.current?.signal
    try {
      await logout(signal)
      if (signal?.aborted) return
      purgeDrafts(`${identity?.email ?? 'hosted'}\n`)
      setIdentity(null)
    } catch (error) {
      if (signal?.aborted) return
      if (error instanceof HostedError && error.status === 401) {
        purgeDrafts(`${identity?.email ?? 'hosted'}\n`)
        setIdentity(null)
      } else setCatalogNotice(STRINGS.errors.hosted.signOut)
    } finally {
      if (!signal?.aborted) setSigningOut(false)
    }
  }

  const submitProject = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    const form = new FormData(event.currentTarget)
    const title = String(form.get('title') ?? '').trim()
    const instructions = String(form.get('instructions') ?? '')
    try {
      if (title === '') return
      await createProject(
        title,
        instructions,
        {
          default_harness: projectHarness || undefined,
          default_model: projectModel || undefined,
        },
        signal,
      )
      if (signal.aborted) return
      setPanel(null)
      setProjectHarness('')
      setProjectModel('')
      await reload()
    } catch (error) {
      actionFailure(error, STRINGS.errors.hosted.createProject, signal)
    } finally {
      endPending()
    }
  }

  const startSecret = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || secret !== null || !beginPending()) return
    try {
      const created = await createSecret(signal)
      if (signal.aborted) return
      const conversation = { kind: 'secret' as const, id: created.id, title: STRINGS.works.hostedWorkspace.secretChat, expires_at_ms: created.expires_at_ms }
      setSecret(conversation)
      select(conversation)
    } catch (error) {
      actionFailure(error, STRINGS.errors.hosted.createSecretChat, signal)
    } finally {
      endPending()
    }
  }

  const startHostedWork = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    try {
      const created = await createHostedWork(STRINGS.works.hostedWorkspace.hostedAgenticWork, signal)
      if (signal.aborted) return
      await refreshWorks()
      select({
        kind: 'work',
        id: created.id,
        title: created.title,
        origin: created.origin,
        harness: created.harness,
        cwd: created.cwd,
        controls: created.controls,
        bridge_capabilities: created.bridge_capabilities,
      })
    } catch (error) {
      actionFailure(error, STRINGS.errors.hosted.startHostedWork, signal)
    } finally {
      endPending()
    }
  }

  const togglePush = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    try {
      if (pushEnabled) {
        await unsubscribePush(signal)
        setPushEnabled(false)
        setCatalogNotice(STRINGS.works.hostedWorkspace.pushAlertsDisabled)
      } else {
        const subscribed = await subscribePush(signal)
        setPushEnabled(subscribed)
        setCatalogNotice(subscribed ? STRINGS.works.hostedWorkspace.pushAlertsEnabled : STRINGS.works.hostedWorkspace.notificationPermissionDenied)
      }
    } catch {
      setCatalogNotice(STRINGS.errors.hosted.updatePushNotifications)
    } finally {
      endPending()
    }
  }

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
