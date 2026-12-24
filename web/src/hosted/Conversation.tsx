import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import { fetchSecretStatus, fetchWorkFiles } from './api'
import { ArtifactPane } from './ArtifactPane'
import { CloudEffortControl } from './CloudEffortControl'
import { CloudTargetControl } from './CloudTargetControl'
import type { Artifact } from './artifacts'
import { pendingForms } from './formProjection'
import { ModelSearchControl } from './ModelSearchControl'
import { liveControlValues, modeControl, thoughtLevelControl } from './modelEffort'
import { PermissionPrompt } from './PermissionPrompt'
import { pendingPermissions } from './permissions'
import { SecretFormPrompt } from './SecretFormPrompt'
import { SecretTurnControls } from './SecretTurnControls'
import { Composer } from '../features/conversation/Composer'
import type { ComposerBuiltinCommand } from '../features/conversation/Composer'
import { DecisionDock } from '../features/decisions/DecisionDock'
import { draftKey, getDraft, purgeDrafts, useDraft } from '../features/conversation/useDraft'
import { Transcript } from '../features/conversation/Transcript'
import { ReadingPane } from '../features/conversation/ReadingPane'
import { DetailsInspector } from '../features/conversation/DetailsInspector'
import { Markdown } from '../features/conversation/Markdown'
import { useProjectedWorkers, useWorkerTreeRows } from '../features/conversation/useProjectedWorkers'
import { CrewStrip } from '../features/conversation/CrewStrip'
import { WorkerInspectorSheet } from '../features/conversation/WorkerInspectorSheet'
import { projectSecretTurns } from './turnProjection'
import { projectSlashState } from '../features/conversation/slashCommands'
import type { Conversation as Selection } from './types'
import { UsageBadge } from './UsageBadge'
import { useConversation } from './useConversation'
import { useHosted } from './store'
import { STRINGS } from '../strings'

const scrollPositions = new Map<string, number>()
const focusWanted = new Map<string, boolean>()

export function Conversation({
  selection,
  onClosed,
  attentionCount = 0,
  focusDecisionId = null,
  onDecisionFocusConsumed,
}: {
  selection: Selection
  onClosed: (id: string) => void
  attentionCount?: number
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}) {
  const view = useConversation(selection, onClosed)
  const identity = useHosted((state) => state.identity)
  const draftId = draftKey(identity?.email ?? 'hosted', selection.kind, selection.id)
  const [draft, setDraft] = useDraft(draftId)
  const [preview, setPreview] = useState<Artifact | null>(null)
  const [expiresAt, setExpiresAt] = useState<number | null>(selection.expires_at_ms ?? null)
  const [showSwitch, setShowSwitch] = useState(false)
  const [showDetails, setShowDetails] = useState(false)
  const [modelControlSignal, setModelControlSignal] = useState(0)
  const [workerInspectorId, setWorkerInspectorId] = useState<string | null>(null)
  const [targetHarness, setTargetHarness] = useState('')
  const scrollRef = useRef<HTMLDivElement>(null)
  const stickRef = useRef(true)
  const sentRef = useRef(false)
  const prependHeightRef = useRef<number | null>(null)
  const restoredRef = useRef(false)
  const [showJump, setShowJump] = useState(false)

  useLayoutEffect(() => {
    const region = scrollRef.current
    if (region === null) return
    if (prependHeightRef.current !== null) {
      region.style.scrollBehavior = 'auto'
      region.scrollTop += region.scrollHeight - prependHeightRef.current
      region.style.scrollBehavior = ''
      prependHeightRef.current = null
    } else if (!restoredRef.current && view.ready) {
      const saved = scrollPositions.get(draftId)
      if (saved !== undefined) {
        region.style.scrollBehavior = 'auto'
        region.scrollTop = Math.min(saved, Math.max(0, region.scrollHeight - region.clientHeight))
        region.style.scrollBehavior = ''
        stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
      } else {
        region.style.scrollBehavior = 'auto'
        region.scrollTop = region.scrollHeight
        region.style.scrollBehavior = ''
        stickRef.current = true
      }
      restoredRef.current = true
      if (focusWanted.get(draftId) === true) document.getElementById('composer-message')?.focus()
    } else if (stickRef.current || sentRef.current) {
      region.scrollTop = region.scrollHeight
      setShowJump(false)
    } else {
      setShowJump(true)
    }
    sentRef.current = false
  }, [view.preview, view.ready, view.rows, draftId])

  useEffect(() => {
    setPreview(null)
    setShowSwitch(false)
    setShowDetails(false)
    setWorkerInspectorId(null)
    setTargetHarness('')
    restoredRef.current = false
    return () => {
      const region = scrollRef.current
      if (restoredRef.current && region !== null) scrollPositions.set(draftId, region.scrollTop)
      focusWanted.set(draftId, document.activeElement instanceof HTMLElement && document.activeElement.id === 'composer-message')
    }
  }, [selection.id, selection.kind, draftId])

  useEffect(() => {
    if (view.closed) setPreview(null)
  }, [view.closed])

  useEffect(() => {
    if (selection.kind !== 'secret') return
    const controller = new AbortController()
    void fetchSecretStatus(selection.id, controller.signal).then((status) => {
      if (!controller.signal.aborted) setExpiresAt(status.expires_at_ms)
    }).catch(() => {})
    return () => controller.abort()
  }, [selection.id, selection.kind])

  useEffect(() => {
    if (selection.kind !== 'secret' || expiresAt === null) return
    const remaining = expiresAt - Date.now()
    if (remaining <= 0) {
      purgeDrafts(draftKey(identity?.email ?? 'hosted', selection.kind, selection.id))
      onClosed(selection.id)
      return
    }
    const timer = window.setTimeout(() => {
      purgeDrafts(draftKey(identity?.email ?? 'hosted', selection.kind, selection.id))
      onClosed(selection.id)
    }, remaining + 100)
    return () => window.clearTimeout(timer)
  }, [expiresAt, identity?.email, onClosed, selection.id, selection.kind])


  const onScroll = () => {
    const region = scrollRef.current
    if (region === null || !restoredRef.current) return
    scrollPositions.set(draftId, region.scrollTop)
    stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
    setShowJump(!stickRef.current)
  }

  const openArtifact = useCallback((artifact: Artifact) => {
    setShowDetails(false)
    setPreview(artifact)
  }, [])

  const openWorker = useCallback((workerId: string) => {
    setShowDetails(false)
    setWorkerInspectorId(workerId)
  }, [])

  const interactive = (selection.kind === 'secret' || selection.kind === 'work') && !view.closed
  const approvals = useMemo(() => interactive ? pendingPermissions(view.liveEvents) : [], [interactive, view.liveEvents])
  const decisionFormsEnabled = (selection.kind === 'secret' || selection.kind === 'work') && !view.closed
  const forms = useMemo(() => decisionFormsEnabled ? pendingForms(view.liveEvents) : [], [decisionFormsEnabled, view.liveEvents])
  const turns = useMemo(() => projectSecretTurns(view.liveEvents), [view.liveEvents])
  const activeTurn = turns.active !== null
  const effectiveControls = selection.kind === 'secret' ? (view.secretControls ?? undefined) : selection.controls
  const thoughtControl = thoughtLevelControl(effectiveControls)
  const liveControls = useMemo(() => liveControlValues(view.liveEvents, selection.id), [view.liveEvents, selection.id])
  const [optimisticEffort, setOptimisticEffort] = useState<string | undefined>(undefined)
  const [optimisticModel, setOptimisticModel] = useState<string | undefined>(undefined)
  useEffect(() => {
    setOptimisticEffort(undefined)
  }, [selection.id, liveControls.effort, thoughtControl.current])
  useEffect(() => {
    setOptimisticModel(undefined)
  }, [selection.id, liveControls.model, effectiveControls?.current_model])
  const workers = useProjectedWorkers(view.workerEvents)
  const workerRows = useWorkerTreeRows(workers, selection.id)
  const inspectedWorker = workerInspectorId === null ? undefined : workers.find((worker) => worker.id === workerInspectorId)
  const canSwitch = selection.kind === 'work' && selection.origin === 'local'
  const controlEffortOptions = liveControls.effortOptions ?? thoughtControl.options
  const slashState = useMemo(
    () => projectSlashState(view.liveEvents, effectiveControls?.commands, selection.harness, selection.id),
    [effectiveControls?.commands, selection.harness, selection.id, view.liveEvents],
  )
  const canControlSession = (selection.kind === 'work' || selection.kind === 'secret') && ((effectiveControls?.models.length ?? 0) > 0 || controlEffortOptions.length > 0)
  const modeControlOptions = modeControl(effectiveControls)
  const controlModeOptions = liveControls.modeOptions ?? modeControlOptions.options
  const supportsMode = (selection.kind === 'work'
    && (selection.origin === 'hosted' || (selection.bridge_capabilities ?? []).includes('set_mode')))
    || selection.kind === 'secret'
  const [optimisticMode, setOptimisticMode] = useState<string | undefined>(undefined)
  useEffect(() => {
    setOptimisticMode(undefined)
  }, [selection.id, liveControls.mode, modeControlOptions.current])
  const currentMode = optimisticMode ?? liveControls.mode ?? modeControlOptions.current ?? controlModeOptions[0]?.value
  const openModelControl = useCallback(() => {
    setModelControlSignal((current) => current + 1)
  }, [])
  const builtinCommands = useMemo<readonly ComposerBuiltinCommand[]>(
    () => canControlSession && !view.closed ? ['tiers'] : [],
    [canControlSession, view.closed],
  )
  const handleBuiltinCommand = useCallback((command: ComposerBuiltinCommand) => {
    if (command === 'tiers') openModelControl()
  }, [openModelControl])
  const canSearchFiles = selection.kind === 'work'
    && selection.origin === 'local'
    && (selection.bridge_capabilities ?? []).includes('file_search')
  const searchSessionFiles = useCallback(
    async (query: string) => {
      if (!canSearchFiles) return []
      try {
        const result = await fetchWorkFiles(selection.id, query)
        return Array.isArray(result.files) ? result.files : []
      } catch {
        return []
      }
    },
    [canSearchFiles, selection.id],
  )

  const submitSwitch = async (event: FormEvent) => {
    event.preventDefault()
    const next = targetHarness.trim()
    if (next === '') return
    const ok = await view.switchHarness(next)
    if (ok) {
      setTargetHarness('')
      setShowSwitch(false)
    }
  }

  const label = selection.kind === 'cloud'
    ? STRINGS.chat.conversation.savedOnHost
    : selection.kind === 'secret'
      ? STRINGS.chat.conversation.secretMemoryOnly
      : selection.origin === 'local'
        ? STRINGS.chat.conversation.localOnThisDevice
        : STRINGS.chat.conversation.liveWork
  const attention = (
    <>
      {selection.kind === 'work' && (
        <span className="work-chip">
          {selection.origin === 'local' ? STRINGS.chat.conversation.remoteLocalWork : STRINGS.chat.conversation.hostedWork}
          {selection.harness ? STRINGS.common.separators.middleDotSuffix(selection.harness) : ''}
        </span>
      )}
      {attentionCount > 0 && <span className="nav-badge">{STRINGS.chat.conversation.needsAttention(attentionCount)}</span>}
      <UsageBadge events={view.liveEvents} logicalId={selection.id} />
    </>
  )
  const modelControl = canControlSession && !view.closed ? (
    <div className="inline-control">
      {supportsMode && controlModeOptions.length > 0 && (
        <select
          className="quiet-button mode-select"
          aria-label={STRINGS.works.localConversation.executionMode}
          value={controlModeOptions.some((option) => option.value === currentMode) ? currentMode : (controlModeOptions[0]?.value ?? '')}
          disabled={!view.ready}
          onChange={(event) => {
            const modeId = event.currentTarget.value
            void view.selectMode(modeId).then((selected) => {
              if (selected) setOptimisticMode(modeId)
            })
          }}
        >
          {controlModeOptions.map((option) => (
            <option key={option.value} value={option.value}>
              {STRINGS.chat.conversation.modeLabel(option.name)}
            </option>
          ))}
        </select>
      )}
      <ModelSearchControl
        currentModel={optimisticModel ?? liveControls.model ?? effectiveControls?.current_model}
        currentEffort={optimisticEffort ?? liveControls.effort ?? (controlEffortOptions.length === 0 && liveControls.effortOptions !== undefined ? undefined : thoughtControl.current)}
        effortOptions={controlEffortOptions}
        disabled={!view.ready}
        search={view.searchModels}
        onSelect={async (modelId) => {
          const selected = await view.selectModel(modelId)
          if (selected) setOptimisticModel(modelId)
          return selected
        }}
        onEffortSelect={async (thoughtLevel) => {
          if (await view.selectEffort(thoughtLevel)) setOptimisticEffort(thoughtLevel)
        }}
        openSignal={modelControlSignal}
      />
    </div>
  ) : undefined

  const actions = (
    <>
      {canSwitch && !view.closed && (
        <button type="button" className="quiet-button" onClick={() => setShowSwitch((v) => !v)}>
          {STRINGS.works.localConversation.switchHarness}
        </button>
      )}
      {!view.closed && (
        <button type="button" className="quiet-button" onClick={() => setShowDetails((value) => !value)}>
          {STRINGS.works.localConversation.details}
        </button>
      )}
      {selection.kind === 'cloud' && !view.closed && (
        <>
          <CloudTargetControl
            chatId={selection.id}
            idle={!view.sending && !activeTurn && (view.preview === null || ['idle', 'saved', 'failed', 'unknown'].includes(view.preview.status))}
            onSwitch={view.switchCloudTarget}
          />
          <CloudEffortControl chatId={selection.id} refreshKey={view.sending} />
        </>
      )}
      {selection.kind === 'secret' && (
        <>
          <span className="memory-chip">
            {expiresAt !== null ? STRINGS.chat.conversation.memoryOnlyExpiry(new Date(expiresAt).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })) : STRINGS.chat.conversation.memoryOnly}
          </span>
          <button type="button" className="quiet-button" onClick={() => void view.closeChat()} disabled={view.closing}>
            {STRINGS.chat.conversation.closeSecretChat}
          </button>
          <span className="menu-note">{STRINGS.chat.conversation.closeSecretNotice}</span>
        </>
      )}
      {selection.kind === 'work' && (
        <>
          <button type="button" className="quiet-button" onClick={() => void view.closeChat()} disabled={view.closing}>
            {STRINGS.chat.conversation.detachWork}
          </button>
          <span className="menu-note">
            {selection.origin === 'local' ? STRINGS.chat.conversation.detachNotice : STRINGS.chat.conversation.closeHostedWorkNotice}
          </span>
        </>
      )}
    </>
  )
  const footer = (
    <>
      {showSwitch && canSwitch && !view.closed && (
        <section className="create-panel" aria-label={STRINGS.works.localConversation.switchHarness}>
          <form className="create-form" onSubmit={(event) => void submitSwitch(event)}>
            <label htmlFor="switch-harness-name">{STRINGS.chat.conversation.targetHarness}</label>
            <input
              id="switch-harness-name"
              type="text"
              maxLength={120}
              value={targetHarness}
              placeholder={STRINGS.chat.conversation.targetHarnessPlaceholder}
              onChange={(event) => setTargetHarness(event.currentTarget.value)}
              required
            />
            <button type="submit">{STRINGS.works.localConversation.switchHarness}</button>
          </form>
        </section>
      )}
      <DecisionDock
        items={[
          ...forms.map((form) => ({
            id: form.id,
            title: form.message,
            origin: selection.kind === 'secret' ? STRINGS.chat.conversation.secretChat : STRINGS.chat.conversation.work,
            scope: selection.title,
            details: STRINGS.chat.forms.typedFormInput,
            body: <SecretFormPrompt chatId={selection.id} pending={form} kind={selection.kind === 'work' ? 'work' : 'secret'} key={form.id} />,
          })),
          ...approvals.map((card) => ({
            id: card.id,
            title: card.title,
            origin: card.origin ?? (selection.kind === 'work' ? (selection.origin === 'local' ? STRINGS.chat.conversation.localWork : STRINGS.chat.conversation.hostedWork) : STRINGS.chat.conversation.secretChat),
            scope: selection.title,
            details: STRINGS.chat.permission.permissionRequest,
            body: <PermissionPrompt key={card.id} card={card} decide={view.decidePermission} />,
          })),
        ]}
        focusDecisionId={focusDecisionId}
        onFocusConsumed={onDecisionFocusConsumed}
      />
      {interactive && (
        <SecretTurnControls turns={turns} stop={view.stopTurn} />
      )}
      {view.earlierHistoryUnavailable && <p className="conversation-notice">{STRINGS.chat.conversation.earlierHistoryUnavailable}</p>}
      {view.notice !== null && <p role="status" className="conversation-notice">{view.notice}</p>}
      <CrewStrip rows={workerRows} onOpenWorker={openWorker} />
      <Composer
        draft={draft}
        setDraft={setDraft}
        control={modelControl}
        slashCommands={slashState.commands}
        harnessSlug={slashState.harness}
        builtinCommands={builtinCommands}
        onBuiltinCommand={handleBuiltinCommand}
        searchFiles={canSearchFiles ? searchSessionFiles : undefined}
        sending={view.sending}
        disabled={view.closed || !view.ready}
        placeholder={STRINGS.works.localConversation.messagePlaceholder}
        onSend={async (textOverride) => {
          const original = textOverride ?? draft
          const text = original.trim()
          if (text === '') return false
          sentRef.current = true
          const accepted = await view.send(text)
          if (accepted && getDraft(draftId) === original) setDraft('')
          else sentRef.current = false
          return accepted
        }}
      />
    </>
  )

  return (
    <>
    <ReadingPane
      title={selection.title}
      label={label}
      attention={attention}
      actions={actions}
      scrollRef={scrollRef}
      onScroll={onScroll}
      inspector={
        !view.closed && preview !== null ? (
          <ArtifactPane artifact={preview} onClose={() => setPreview(null)} />
        ) : showDetails && !view.closed ? (
          <DetailsInspector events={view.liveEvents} workers={workers} onClose={() => setShowDetails(false)} />
        ) : undefined
      }
      footer={footer}
    >
      {view.canLoadOlder && (
        <div className="history-more">
          <button
            type="button"
            className="quiet-button"
            disabled={view.loadingOlder}
            onClick={() => {
              prependHeightRef.current = scrollRef.current?.scrollHeight ?? null
              view.loadOlder()
            }}
          >
            {STRINGS.chat.history.loadOlder}
          </button>
        </div>
      )}
      <Transcript events={view.events} rows={view.rows} workers={workers} onOpenWorker={openWorker} onPreview={openArtifact} />
      {view.preview !== null && view.preview.status !== 'idle' && view.preview.status !== 'saved' && (
        <section className="provisional-preview" aria-label={STRINGS.chat.conversation.unsavedReplyPreview}>
          <div className="row-meta">
            {STRINGS.chat.conversation.unsavedPrefix} {STRINGS.chat.conversation.attemptStatus(view.preview.status)}
          </div>
          {typeof view.preview.text === 'string' && view.preview.text !== '' && <Markdown source={view.preview.text} />}
        </section>
      )}
      {(showJump || !view.atLatest) && (
        <button
          type="button"
          className="jump-latest"
          onClick={() => {
            view.returnToLatest()
            stickRef.current = true
            if (scrollRef.current !== null) scrollRef.current.scrollTop = scrollRef.current.scrollHeight
            setShowJump(false)
          }}
        >
          {view.atLatest ? STRINGS.chat.history.jumpToLatest : STRINGS.chat.history.returnToLatest}
        </button>
      )}
    </ReadingPane>
    {inspectedWorker !== undefined && (
      <WorkerInspectorSheet
        worker={inspectedWorker}
        workers={workers}
        rootId={selection.id}
        onOpenWorker={setWorkerInspectorId}
        onClose={() => setWorkerInspectorId(null)}
      />
    )}
    </>
  )
}
