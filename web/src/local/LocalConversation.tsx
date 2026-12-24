import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import type { Artifact } from '../hosted/artifacts'
import { ArtifactPane } from '../hosted/ArtifactPane'
import { pendingForms } from '../hosted/formProjection'
import { ModelSearchControl } from '../hosted/ModelSearchControl'
import { PermissionPrompt } from '../hosted/PermissionPrompt'
import type { PermissionDecision } from '../hosted/permissions'
import { pendingPermissions } from '../hosted/permissions'
import { SecretTurnControls } from '../hosted/SecretTurnControls'
import { Composer } from '../features/conversation/Composer'
import type { ComposerBuiltinCommand } from '../features/conversation/Composer'
import { draftKey, getDraft, useDraft } from '../features/conversation/useDraft'
import { Transcript } from '../features/conversation/Transcript'
import { ReadingPane } from '../features/conversation/ReadingPane'
import { DetailsInspector } from '../features/conversation/DetailsInspector'
import { DecisionDock } from '../features/decisions/DecisionDock'
import { projectSecretTurns } from '../hosted/turnProjection'
import { projectSlashState } from '../features/conversation/slashCommands'
import { useProjectedWorkers, useWorkerTreeRows } from '../features/conversation/useProjectedWorkers'
import { CrewStrip } from '../features/conversation/CrewStrip'
import { WorkerInspectorSheet } from '../features/conversation/WorkerInspectorSheet'
import { UsageBadge } from '../hosted/UsageBadge'
import type { Harness } from './api'
import { replyError } from './api'
import { useLocalEvents } from './useLocalEvents'
import { LocalFormPrompt } from './LocalFormPrompt'
import { useLocalSessionControls } from './useLocalSessionControls'
import { liveControlValues, modeControl, thoughtLevelControl } from '../hosted/modelEffort'
import { STRINGS } from '../strings'

const scrollPositions = new Map<string, number>()
const focusWanted = new Map<string, boolean>()

type Props = {
  id: string
  title?: string
  harnessSlug?: string
  active: boolean
  busy: boolean
  harnesses: Harness[]
  onResume: () => Promise<boolean>
  onRelease: () => void
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}

export function LocalConversation({ id, title, harnessSlug, active, busy, harnesses, onResume, onRelease, focusDecisionId = null, onDecisionFocusConsumed }: Props) {
  const { events, liveEvents, workerEvents, rows, ready, failed, canLoadOlder, loadingOlder, atLatest, loadOlder, returnToLatest } = useLocalEvents(id)
  const draftId = draftKey('local', 'session', id)
  const [draft, setDraft] = useDraft(draftId)
  const [preview, setPreview] = useState<Artifact | null>(null)
  const [notice, setNotice] = useState('')
  const [sending, setSending] = useState(false)
  const [actionBusy, setActionBusy] = useState(false)
  const [switchTarget, setSwitchTarget] = useState('')
  const [showBridge, setShowBridge] = useState(false)
  const [showDetails, setShowDetails] = useState(false)
  const [modelControlSignal, setModelControlSignal] = useState(0)
  const [workerInspectorId, setWorkerInspectorId] = useState<string | null>(null)
  const [showJump, setShowJump] = useState(false)
  const [bridgeHost, setBridgeHost] = useState('')
  const [bridgeToken, setBridgeToken] = useState('')
  const [bridged, setBridged] = useState(false)
  const notifiedIds = useRef<Set<string>>(new Set())
  const scrollRef = useRef<HTMLDivElement>(null)
  const stickRef = useRef(true)
  const restoredRef = useRef(false)
  const prependHeightRef = useRef<number | null>(null)

  const projectedApprovals = useMemo(() => active ? pendingPermissions(liveEvents) : [], [active, liveEvents])
  const projectedForms = useMemo(() => active ? pendingForms(liveEvents) : [], [active, liveEvents])
  const [liveDecisionIds, setLiveDecisionIds] = useState<ReadonlySet<string> | null>(null)
  const turns = useMemo(() => projectSecretTurns(liveEvents), [liveEvents])
  const workers = useProjectedWorkers(workerEvents)
  const workerRows = useWorkerTreeRows(workers, id)
  const inspectedWorker = workerInspectorId === null ? undefined : workers.find((worker) => worker.id === workerInspectorId)

  const decisionKey = [...projectedApprovals.map((card) => `p:${card.id}`), ...projectedForms.map((form) => `f:${form.id}`)]
    .sort()
    .join('|')

  useEffect(() => {
    window.dispatchEvent(new Event('acpc-local-decisions'))
  }, [decisionKey])

  useEffect(() => {
    let cancelled = false
    if (!active || decisionKey === '') {
      setLiveDecisionIds(decisionKey === '' ? new Set() : null)
      return
    }
    const api = window.acpcLocal
    if (api === undefined) {
      setLiveDecisionIds(null)
      return
    }
    void (async () => {
      try {
        const reply = await api.decisions(id)
        if (cancelled) return
        if (reply.status !== 200 || reply.data === null) {
          setLiveDecisionIds(null)
          return
        }
        const ids = new Set<string>()
        for (const entry of reply.data) {
          const direct = entry.card?.decision_id
          const nested = entry.card?.card?.decision_id
          if (typeof direct === 'string') ids.add(direct)
          if (typeof nested === 'string') ids.add(nested)
        }
        setLiveDecisionIds(ids)
      } catch {
        if (!cancelled) setLiveDecisionIds(null)
      }
    })()
    return () => {
      cancelled = true
    }
  }, [active, decisionKey, id])

  const approvals = liveDecisionIds === null
    ? []
    : projectedApprovals.filter((card) => liveDecisionIds.has(card.id))
  const forms = liveDecisionIds === null
    ? []
    : projectedForms.filter((form) => liveDecisionIds.has(form.id))

  useEffect(() => {
    restoredRef.current = false
    prependHeightRef.current = null
    setWorkerInspectorId(null)
  }, [draftId])

  useLayoutEffect(() => {
    const region = scrollRef.current
    if (region === null) return
    if (prependHeightRef.current !== null) {
      region.style.scrollBehavior = 'auto'
      region.scrollTop += region.scrollHeight - prependHeightRef.current
      region.style.scrollBehavior = ''
      prependHeightRef.current = null
      return
    }
    if (!restoredRef.current && ready) {
      const saved = scrollPositions.get(draftId)
      if (saved === undefined) {
        region.style.scrollBehavior = 'auto'
        region.scrollTop = region.scrollHeight
        region.style.scrollBehavior = ''
        stickRef.current = true
      } else {
        region.style.scrollBehavior = 'auto'
        region.scrollTop = Math.min(saved, Math.max(0, region.scrollHeight - region.clientHeight))
        region.style.scrollBehavior = ''
        stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
      }
      restoredRef.current = true
      if (focusWanted.get(draftId) === true) document.getElementById('composer-message')?.focus()
      return
    }
    if (stickRef.current) region.scrollTop = region.scrollHeight
  }, [ready, rows, draftId])

  useEffect(() => {
    return () => {
      const region = scrollRef.current
      if (restoredRef.current && region !== null) scrollPositions.set(draftId, region.scrollTop)
      focusWanted.set(draftId, document.activeElement instanceof HTMLElement && document.activeElement.id === 'composer-message')
    }
  }, [draftId])

  const saveScroll = () => {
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

  useEffect(() => {
    const api = window.acpcLocal
    if (api === undefined || !active) {
      setBridged(false)
      return
    }
    let cancelled = false
    void api.bridgeStatus(id).then((value) => {
      if (!cancelled) setBridged(value === true)
    }).catch(() => {})
    return () => {
      cancelled = true
    }
  }, [active, id])

  useEffect(() => {
    const api = window.acpcLocal
    if (api === undefined || !active) return
    for (const card of approvals) {
      if (!notifiedIds.current.has(card.id)) {
        notifiedIds.current.add(card.id)
        if (!document.hasFocus()) void api.notify(STRINGS.works.localConversation.approvalNotificationTitle, STRINGS.works.localConversation.notificationBody)
      }
    }
    for (const form of forms) {
      if (!notifiedIds.current.has(form.id)) {
        notifiedIds.current.add(form.id)
        if (!document.hasFocus()) void api.notify(STRINGS.works.localConversation.formNotificationTitle, STRINGS.works.localConversation.notificationBody)
      }
    }
  }, [active, approvals, forms])

  const send = async (textOverride?: string): Promise<boolean> => {
    const api = window.acpcLocal
    const original = textOverride ?? draft
    if (api === undefined || sending || busy || original.trim() === '' || original.length > 3000) return false
    setSending(true)
    try {
      if (!active) {
        setNotice(STRINGS.works.localConversation.resumingBeforeSend)
        const resumed = await onResume()
        if (!resumed) {
          setNotice(STRINGS.errors.local.resumeSavedSessionDraftPreserved)
          return false
        }
      }
      const reply = await api.prompt(id, original)
      if (reply.status === 202) {
        if (getDraft(draftId) === original) setDraft('')
        setNotice('')
        return true
      }
      setNotice(replyError(reply, STRINGS.errors.local.sendMessage))
      return false
    } catch {
      setNotice(STRINGS.errors.local.sendMessage)
      return false
    } finally {
      setSending(false)
    }
  }

  const decidePermission = useCallback(
    async (decisionId: string, decision: PermissionDecision): Promise<boolean> => {
      const api = window.acpcLocal
      if (api === undefined || !active) return false
      try {
        const reply = await api.resolvePermission(id, decisionId, decision)
        if (reply.status >= 200 && reply.status < 300) return true
        setNotice(replyError(reply, STRINGS.errors.local.recordApprovalDecision))
        return false
      } catch {
        setNotice(STRINGS.errors.local.recordApprovalDecision)
        return false
      }
    },
    [active, id],
  )

  const stopTurn = useCallback(
    async (turnId: string): Promise<boolean> => {
      const api = window.acpcLocal
      if (api === undefined || !active) return false
      try {
        const reply = await api.cancelTurn(id, turnId)
        return reply.status >= 200 && reply.status < 300 && reply.data?.requested === true
      } catch {
        return false
      }
    },
    [active, id],
  )

  const switchHarness = async () => {
    const api = window.acpcLocal
    if (api === undefined || !active || switchTarget === '' || actionBusy) return
    setActionBusy(true)
    setNotice(STRINGS.works.localConversation.switchingHarness(switchTarget))
    try {
      const reply = await api.switchHarness(id, switchTarget)
      if (reply.status >= 200 && reply.status < 300) {
        setNotice(STRINGS.works.localConversation.switchedHarness(switchTarget))
        setSwitchTarget('')
        await refreshControls()
      } else {
        setNotice(
          replyError(reply, STRINGS.errors.local.switchHarnessTurnOrTarget),
        )
      }
    } catch {
      setNotice(STRINGS.errors.local.switchHarness)
    } finally {
      setActionBusy(false)
    }
  }

  const connectBridge = async (event: FormEvent) => {
    event.preventDefault()
    const api = window.acpcLocal
    if (api === undefined || !active || actionBusy) return
    setActionBusy(true)
    try {
      const result = await api.bridgeConnect(
        id,
        switchTarget || harnesses[0]?.id || 'local',
        bridgeHost,
        bridgeToken,
      )
      if (result.ok) {
        setBridged(true)
        setShowBridge(false)
        setBridgeToken('')
        setNotice(STRINGS.works.localConversation.bridgeConnected)
      } else {
        setNotice(result.error ?? STRINGS.errors.local.connectRemoteBridge)
      }
    } finally {
      setActionBusy(false)
    }
  }

  const disconnectBridge = async () => {
    const api = window.acpcLocal
    if (api === undefined || actionBusy) return
    setActionBusy(true)
    try {
      await api.bridgeDisconnect(id)
      setBridged(false)
      setNotice(STRINGS.works.localConversation.bridgeDisconnected)
    } finally {
      setActionBusy(false)
    }
  }

  const {
    controls,
    selectedMode,
    busy: controlsBusy,
    refreshControls,
    searchModels,
    selectModel,
    selectEffort,
    selectMode,
  } = useLocalSessionControls(id, active, setNotice)
  const thoughtControl = thoughtLevelControl(controls)
  const activeModeControl = modeControl(controls)
  const liveControls = useMemo(() => liveControlValues(liveEvents, id), [liveEvents, id])
  const controlEffortOptions = liveControls.effortOptions ?? thoughtControl.options
  const controlModeOptions = liveControls.modeOptions ?? activeModeControl.options
  const slashState = useMemo(
    () => projectSlashState(liveEvents, controls?.commands, harnessSlug, id),
    [controls?.commands, harnessSlug, id, liveEvents],
  )
  const searchSessionFiles = useCallback(
    async (query: string) => {
      const searchFiles = window.acpcLocal?.searchFiles
      if (searchFiles === undefined || !active) return []
      try {
        const reply = await searchFiles(id, query)
        if (reply.status === 200 && reply.data !== null) return reply.data.files
      } catch {
        return []
      }
      return []
    },
    [active, id],
  )
  const currentMode = liveControls.mode ?? activeModeControl.current ?? selectedMode ?? controlModeOptions[0]?.value ?? 'manual'
  const openModelControl = useCallback(() => {
    setModelControlSignal((current) => current + 1)
  }, [])
  const builtinCommands = useMemo<readonly ComposerBuiltinCommand[]>(() => {
    if (!active) return ['connect']
    return ['tiers', 'bridge']
  }, [active])
  const handleBuiltinCommand = useCallback((command: ComposerBuiltinCommand) => {
    if (command === 'connect') void onResume()
    else if (command === 'tiers') openModelControl()
    else if (command === 'bridge') setShowBridge(true)
  }, [onResume, openModelControl])

  const modelControl = active ? (
    <div className="inline-control">
      <select
        className="quiet-button mode-select"
        aria-label={STRINGS.works.localConversation.executionMode}
        value={controlModeOptions.some((option) => option.value === currentMode) ? currentMode : (controlModeOptions[0]?.value ?? '')}
        disabled={actionBusy || busy || controlsBusy}
        onChange={(event) => void selectMode(event.currentTarget.value)}
      >
        {controlModeOptions.map((option) => (
          <option key={option.value} value={option.value}>
            {STRINGS.chat.conversation.modeLabel(option.name)}
          </option>
        ))}
      </select>
      <ModelSearchControl
        currentModel={liveControls.model ?? controls?.current_model}
        currentEffort={liveControls.effort ?? (controlEffortOptions.length === 0 && liveControls.effortOptions !== undefined ? undefined : thoughtControl.current)}
        effortOptions={controlEffortOptions}
        disabled={actionBusy || busy || controlsBusy}
        search={searchModels}
        onSelect={selectModel}
        onEffortSelect={selectEffort}
        openSignal={modelControlSignal}
      />
    </div>
  ) : undefined

  const attention = (
    <>
      {bridged && <span className="work-chip">{STRINGS.works.localConversation.bridgeLive}</span>}
      <UsageBadge events={liveEvents} logicalId={id} />
    </>
  )
  const actions = (
    <>
      {active && harnesses.length > 1 && (
        <>
          <select
            aria-label={STRINGS.works.localConversation.switchHarness}
            value={switchTarget}
            disabled={actionBusy || busy}
            onChange={(event) => setSwitchTarget(event.currentTarget.value)}
          >
            <option value="">{STRINGS.works.localConversation.switchHarnessEllipsis}</option>
            {harnesses.map((item) => (
              <option key={item.id} value={item.id}>
                {item.id}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="quiet-button"
            disabled={actionBusy || busy || switchTarget === ''}
            onClick={() => void switchHarness()}
          >
            {STRINGS.works.localConversation.switch}
          </button>
        </>
      )}
      <button type="button" className="quiet-button" onClick={() => setShowDetails((value) => !value)}>
        {STRINGS.works.localConversation.details}
      </button>
      {active &&
        (bridged ? (
          <button
            type="button"
            className="quiet-button"
            disabled={actionBusy || busy}
            onClick={() => void disconnectBridge()}
          >
            {STRINGS.works.localConversation.disconnectBridge}
          </button>
        ) : (
          <button
            type="button"
            className="quiet-button"
            disabled={actionBusy || busy}
            onClick={() => setShowBridge((v) => !v)}
          >
            {STRINGS.works.localConversation.remoteBridge}
          </button>
        ))}
      {active ? (
        <button type="button" className="quiet-button" disabled={busy} onClick={onRelease}>
          {STRINGS.works.localConversation.stopSession}
        </button>
      ) : (
        <button type="button" className="quiet-button" disabled={busy} onClick={onResume}>
          {STRINGS.works.localConversation.connect}
        </button>
      )}
    </>
  )
  const footer = (
    <>
      {showBridge && active && (
        <section className="create-panel" aria-label={STRINGS.works.localConversation.connectRemoteBridge}>
          <form className="create-form" onSubmit={(event) => void connectBridge(event)}>
            <label htmlFor="bridge-host">{STRINGS.works.localConversation.hostedServerOrigin}</label>
            <input
              id="bridge-host"
              type="url"
              value={bridgeHost}
              placeholder={STRINGS.works.localConversation.hostedServerOriginPlaceholder}
              onChange={(event) => setBridgeHost(event.currentTarget.value)}
              required
            />
            <label htmlFor="bridge-token">{STRINGS.works.localConversation.nativeJwt}</label>
            <input
              id="bridge-token"
              type="password"
              value={bridgeToken}
              onChange={(event) => setBridgeToken(event.currentTarget.value)}
              required
            />
            <button type="submit" disabled={actionBusy}>
              {STRINGS.works.localConversation.attachLiveWork}
            </button>
          </form>
        </section>
      )}
      <DecisionDock
        items={[
          ...forms.map((form) => ({
            id: form.id,
            title: form.message,
            origin: STRINGS.works.localConversation.localOnThisDevice,
            scope: title ?? id.slice(0, 8),
            details: STRINGS.works.localConversation.typedFormInput,
            body: <LocalFormPrompt sessionId={id} pending={form} key={form.id} />,
          })),
          ...approvals.map((card) => ({
            id: card.id,
            title: card.title,
            origin: card.origin ?? STRINGS.works.localConversation.localOnThisDevice,
            scope: title ?? id.slice(0, 8),
            details: STRINGS.works.localConversation.permissionRequest,
            body: <PermissionPrompt key={card.id} card={card} decide={decidePermission} />,
          })),
        ]}
        focusDecisionId={focusDecisionId}
        onFocusConsumed={onDecisionFocusConsumed}
      />
      {active && <SecretTurnControls turns={turns} stop={stopTurn} />}
      {failed && (
        <p role="status" className="conversation-notice">
          {STRINGS.works.localConversation.reconnecting}
        </p>
      )}
      {notice !== '' && (
        <p role="status" className="conversation-notice">
          {notice}
        </p>
      )}
      <CrewStrip rows={workerRows} onOpenWorker={openWorker} />
      <Composer
        draft={draft}
        setDraft={setDraft}
        control={modelControl}
        slashCommands={slashState.commands}
        harnessSlug={slashState.harness}
        builtinCommands={builtinCommands}
        onBuiltinCommand={handleBuiltinCommand}
        searchFiles={active ? searchSessionFiles : undefined}
        sending={sending}
        disabled={busy}
        placeholder={active ? STRINGS.works.localConversation.messagePlaceholder : STRINGS.works.localConversation.resumePlaceholder}
        onSend={(textOverride) => {
          stickRef.current = true
          return send(textOverride)
        }}
      />
    </>
  )

  return (
    <>
    <ReadingPane
      title={title ?? id.slice(0, 8)}
      label={STRINGS.works.localConversation.localOnThisDevice}
      attention={attention}
      actions={actions}
      scrollRef={scrollRef}
      onScroll={saveScroll}
      inspector={
        preview !== null ? (
          <ArtifactPane artifact={preview} onClose={() => setPreview(null)} />
        ) : showDetails ? (
          <DetailsInspector events={liveEvents} workers={workers} onClose={() => setShowDetails(false)} />
        ) : undefined
      }
      footer={footer}
    >
      {canLoadOlder && (
        <p className="conversation-notice">
          <button type="button" className="quiet-button" disabled={loadingOlder} onClick={() => {
            prependHeightRef.current = scrollRef.current?.scrollHeight ?? null
            loadOlder()
          }}>
            {loadingOlder ? STRINGS.chat.history.loadingOlder : STRINGS.chat.history.loadOlder}
          </button>
        </p>
      )}
      <Transcript events={events} rows={rows} workers={workers} onOpenWorker={openWorker} onPreview={openArtifact} />
      {(showJump || !atLatest) && (
        <button
          type="button"
          className="jump-latest"
          onClick={() => {
            returnToLatest()
            stickRef.current = true
            if (scrollRef.current !== null) scrollRef.current.scrollTop = scrollRef.current.scrollHeight
            setShowJump(false)
          }}
        >
          {atLatest ? STRINGS.chat.history.jumpToLatest : STRINGS.chat.history.returnToLatest}
        </button>
      )}
    </ReadingPane>
    {inspectedWorker !== undefined && (
      <WorkerInspectorSheet
        worker={inspectedWorker}
        workers={workers}
        rootId={id}
        onOpenWorker={setWorkerInspectorId}
        onClose={() => setWorkerInspectorId(null)}
      />
    )}
    </>
  )
}
