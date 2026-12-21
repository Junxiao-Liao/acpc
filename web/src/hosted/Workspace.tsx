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
} from './api'
import { Conversation } from './Conversation'
import { NewChatComposer } from './NewChatComposer'
import { ProjectInspector } from './ProjectInspector'
import { pushCapable, subscribePush, unsubscribePush } from './push'
import { Sidebar } from './Sidebar'
import { TargetCatalogFields } from './TargetCatalogFields'
import { useAttention } from './useAttention'
import { useHosted } from './store'
import type { AttentionItem, Conversation as ConversationSelection, Project, RemoteWorkSummary } from './types'
import { useCatalog } from './useCatalog'
import { subscribeLiveChanges } from './liveChanges'
import { draftKey, purgeDrafts } from '../features/conversation/useDraft'
import { STRINGS } from '../strings'

function initiallyCollapsed(): boolean {
  return typeof window.matchMedia === 'function' && window.matchMedia('(max-width: 850px)').matches
}

export function Workspace() {
  const active = useHosted((state) => state.active)
  const identity = useHosted((state) => state.identity)
  const select = useHosted((state) => state.select)
  const setIdentity = useHosted((state) => state.setIdentity)
  const {
    projects,
    chats,
    catalogNotice,
    setCatalogNotice,
    reload,
    lifetime,
    staleOlder,
    hasMoreProjects,
    hasMoreChats,
    projectChatMore,
    loadMoreProjects,
    loadMoreChats,
    loadProjectChats,
  } = useCatalog(setIdentity)
  const attentionApi = useAttention()
  const [works, setWorks] = useState<RemoteWorkSummary[]>([])
  const [panel, setPanel] = useState<'project' | null>(null)
  const [projectHarness, setProjectHarness] = useState('')
  const [projectModel, setProjectModel] = useState('')
  const [inspectingProject, setInspectingProject] = useState<Project | null>(null)
  const [secret, setSecret] = useState<{ kind: 'secret'; id: string; title: string; expires_at_ms?: number } | null>(null)
  const [collapsed, setCollapsed] = useState(initiallyCollapsed)
  const [signingOut, setSigningOut] = useState(false)
  const [pending, setPending] = useState(false)
  const [pushAvailable, setPushAvailable] = useState(false)
  const [pushEnabled, setPushEnabled] = useState(false)
  const [attentionFocus, setAttentionFocus] = useState<{ conversationId: string; decisionId: string } | null>(null)
  const [attentionChooserOpen, setAttentionChooserOpen] = useState(false)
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
      purgeDrafts(`${identity?.email ?? "hosted"}\n`)
      setIdentity(null)
    } catch (error) {
      if (signal?.aborted) return
      if (error instanceof HostedError && error.status === 401) {
        purgeDrafts(`${identity?.email ?? "hosted"}\n`)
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

  const attentionLabel = useCallback((item: AttentionItem): string => {
    let sessionTitle = item.id.slice(0, 8)
    if (item.kind === 'cloud') sessionTitle = chats?.find((chat) => chat.id === item.id)?.title ?? STRINGS.works.hostedWorkspace.savedChatFallback(sessionTitle)
    else if (item.kind === 'work') sessionTitle = works.find((work) => work.id === item.id)?.title ?? STRINGS.works.hostedWorkspace.workFallback(sessionTitle)
    else if (item.kind === 'secret') sessionTitle = secret?.id === item.id ? secret.title : STRINGS.works.hostedWorkspace.secretChat
    return STRINGS.works.hostedWorkspace.attentionLabel(sessionTitle, item.kind, item.type)
  }, [chats, secret, works])

  const openAttentionList = useCallback(async () => {
    const signal = lifetime.current?.signal
    const valid = await attentionApi.refresh()
    if (signal?.aborted) return
    if (valid.length === 0) {
      setCatalogNotice(STRINGS.works.hostedWorkspace.noPendingRequests)
      return
    }
    if (valid.length === 1) {
      void openAttention(valid[0].decision_id)
      return
    }
    setAttentionChooserOpen(true)
  }, [attentionApi, lifetime])

  const openAttention = useCallback(async (decisionId?: string) => {
    const signal = lifetime.current?.signal
    const valid = await attentionApi.refresh()
    if (signal?.aborted) return
    const item: AttentionItem | undefined = decisionId === undefined
      ? valid[0]
      : valid.find((entry) => entry.decision_id === decisionId)
    if (item === undefined) {
      setCatalogNotice(STRINGS.works.hostedWorkspace.requestNoLongerPending)
      return
    }
    if (typeof item.expires_at_ms === 'number' && item.expires_at_ms <= Date.now()) {
      setCatalogNotice(STRINGS.works.hostedWorkspace.secretRequestExpired)
      return
    }
    let conversation: ConversationSelection | null = null
    if (item.kind === 'work') {
      const currentWorks = works.some((work) => work.id === item.id) ? works : await refreshWorks()
      if (signal?.aborted) return
      const work = currentWorks.find((entry) => entry.id === item.id)
      if (work !== undefined) {
        conversation = {
          kind: 'work',
          id: work.id,
          title: work.title,
          origin: work.origin,
          harness: work.harness,
          cwd: work.cwd,
          controls: work.controls,
          bridge_capabilities: work.bridge_capabilities,
        }
      }
    } else if (item.kind === 'secret') {
      conversation = { kind: 'secret', id: item.id, title: STRINGS.works.hostedWorkspace.secretChat }
      setSecret({ kind: 'secret', id: item.id, title: STRINGS.works.hostedWorkspace.secretChat })
    } else {
      const chat = chats?.find((entry) => entry.id === item.id)
      conversation = { kind: 'cloud', id: item.id, title: chat?.title ?? STRINGS.works.hostedWorkspace.savedChat }
    }
    if (conversation === null) {
      setCatalogNotice(STRINGS.works.hostedWorkspace.sessionUnreachable)
      return
    }
    setAttentionFocus({ conversationId: conversation.id, decisionId: item.decision_id })
    setAttentionChooserOpen(false)
    select(conversation)
  }, [attentionApi, chats, lifetime, refreshWorks, select, setCatalogNotice, works])

  useEffect(() => {
    if (attentionApi.notificationDecision !== null) {
      void openAttention(attentionApi.notificationDecision)
      attentionApi.clearNotificationDecision()
    }
  }, [attentionApi, openAttention])

  const moreActions = (
    <details className="more-actions">
      <summary>{STRINGS.works.hostedWorkspace.moreActions}</summary>
      <button type="button" className="quiet-button" disabled={pending} onClick={() => setPanel(panel === 'project' ? null : 'project')}>
        {STRINGS.works.hostedWorkspace.newProject}
      </button>
      <button type="button" className="quiet-button" disabled={pending} onClick={() => void startHostedWork()}>
        {STRINGS.works.hostedWorkspace.newHostedWork}
      </button>
      <button type="button" className="quiet-button" disabled={pending || secret !== null} onClick={() => void startSecret()}>
        {STRINGS.works.hostedWorkspace.newSecretChat}
      </button>
      {pushAvailable && (
        <button type="button" className="quiet-button" disabled={pending} onClick={() => void togglePush()}>
          {pushEnabled ? STRINGS.works.hostedWorkspace.disableAlerts : STRINGS.works.hostedWorkspace.enableAlerts}
        </button>
      )}
      <button type="button" className="quiet-button" onClick={() => void reload()}>
        {STRINGS.works.hostedWorkspace.refreshCatalog}
      </button>
    </details>
  )

  return (
    <div className="workspace">
      {panel === 'project' && (
        <section className="create-panel" aria-label={STRINGS.works.hostedWorkspace.newProject}>
          <form onSubmit={submitProject} className="create-form">
            <label htmlFor="project-title">{STRINGS.works.hostedWorkspace.projectTitle}</label>
            <input id="project-title" name="title" type="text" maxLength={200} required />
            <label htmlFor="project-instructions">{STRINGS.works.hostedWorkspace.instructions}</label>
            <textarea id="project-instructions" name="instructions" rows={3} maxLength={3000} />
            <TargetCatalogFields
              idPrefix="project-default"
              harness={projectHarness}
              model={projectModel}
              disabled={pending}
              onChange={(harness, model) => {
                setProjectHarness(harness)
                setProjectModel(model)
              }}
            />
            <button type="submit" disabled={pending}>{STRINGS.works.hostedWorkspace.createProject}</button>
          </form>
        </section>
      )}
      {catalogNotice !== null && (
        <p role="status" className="catalog-notice">
          {catalogNotice}
        </p>
      )}
      {attentionChooserOpen && attentionApi.items.length > 1 && (
        <section className="attention-chooser" aria-label={STRINGS.works.hostedWorkspace.pendingRequests}>
          <div className="panel-header-row">
            <strong>{STRINGS.works.hostedWorkspace.chooseRequest}</strong>
            <button type="button" className="quiet-button" onClick={() => setAttentionChooserOpen(false)}>{STRINGS.common.actions.close}</button>
          </div>
          {attentionApi.items.map((item) => (
            <button
              type="button"
              key={item.decision_id}
              className="attention-choice"
              onClick={() => void openAttention(item.decision_id)}
            >
              {attentionLabel(item)}
            </button>
          ))}
        </section>
      )}
      <div className="workspace-body">
        <Sidebar
          projects={projects ?? []}
          chats={chats ?? []}
          projectChatMore={projectChatMore}
          hasMoreProjects={hasMoreProjects}
          hasMoreChats={hasMoreChats}
          staleOlder={staleOlder}
          onLoadMoreProjects={() => void loadMoreProjects()}
          onLoadMoreChats={() => void loadMoreChats()}
          works={works}
          active={active}
          secret={secret}
          collapsed={collapsed}
          onToggle={() => setCollapsed(!collapsed)}
          onSelect={(conversation) => select(conversation)}
          onInspectProject={(project) => setInspectingProject(project)}
          onLoadProjectChats={(projectId, reset) => void loadProjectChats(projectId, reset)}
          onNewChat={() => select(null)}
          onSignOut={() => void signOut()}
          signingOut={signingOut}
          attentionCount={attentionApi.items.length}
          onOpenAttention={() => void openAttentionList()}
          actions={moreActions}
        />
        <main className="workspace-main">
          {active === null ? (
            <NewChatComposer
              identity={identity?.email ?? 'hosted'}
              projects={projects ?? []}
              onCreated={(chat) => {
                select(chat)
                void reload()
              }}
            />
          ) : (
            <Conversation
              key={`${active.kind}-${active.id}`}
              selection={active}
              onClosed={conversationClosed}
              attentionCount={attentionApi.items.length}
              focusDecisionId={attentionFocus?.conversationId === active.id ? attentionFocus.decisionId : null}
              onDecisionFocusConsumed={() => setAttentionFocus(null)}
            />
          )}
        </main>
        {inspectingProject !== null && (
          <ProjectInspector
            project={inspectingProject}
            onUpdated={reload}
            onClose={() => setInspectingProject(null)}
          />
        )}
      </div>
    </div>
  )
}
