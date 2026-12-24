import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'

import type { Artifact } from '../../hosted/artifacts/artifacts'
import { pendingForms } from '../../hosted/projection/formProjection'
import { pendingPermissions } from '../../hosted/auth/permissions'
import { projectSecretTurns } from '../../hosted/projection/turnProjection'
import type { ComposerBuiltinCommand } from '../../features/conversation/composer/Composer'
import { draftKey, useDraft } from '../../features/conversation/useDraft'
import { projectSlashState } from '../../features/conversation/slashCommands'
import { useProjectedWorkers, useWorkerTreeRows } from '../../features/conversation/useProjectedWorkers'
import type { Harness } from '../api'
import { useLocalConversationActions } from './useLocalConversationActions'
import { useLocalEvents } from './useLocalEvents'
import { useLocalSessionControls } from './useLocalSessionControls'
import { liveControlValues, modeControl, thoughtLevelControl } from '../../hosted/controls/modelEffort'
import { STRINGS } from '../../strings'

const scrollPositions = new Map<string, number>()
const focusWanted = new Map<string, boolean>()

type LocalConversationViewOptions = {
  id: string
  active: boolean
  busy: boolean
  harnessSlug?: string
  harnesses: Harness[]
  onResume: () => Promise<boolean>
}

export function useLocalConversationView({ id, active, busy, harnessSlug, harnesses, onResume }: LocalConversationViewOptions) {
  const events = useLocalEvents(id)
  const draftId = draftKey('local', 'session', id)
  const [draft, setDraft] = useDraft(draftId)
  const [preview, setPreview] = useState<Artifact | null>(null)
  const [notice, setNotice] = useState('')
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

  const projectedApprovals = useMemo(() => active ? pendingPermissions(events.liveEvents) : [], [active, events.liveEvents])
  const projectedForms = useMemo(() => active ? pendingForms(events.liveEvents) : [], [active, events.liveEvents])
  const [liveDecisionIds, setLiveDecisionIds] = useState<ReadonlySet<string> | null>(null)
  const turns = useMemo(() => projectSecretTurns(events.liveEvents), [events.liveEvents])
  const workers = useProjectedWorkers(events.workerEvents)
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
    if (!restoredRef.current && events.ready) {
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
  }, [events.ready, events.rows, draftId])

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

  const controlsState = useLocalSessionControls(id, active, setNotice)
  const actions = useLocalConversationActions({
    id,
    active,
    busy,
    harnesses,
    draft,
    draftId,
    setDraft,
    setNotice,
    onResume,
    refreshControls: controlsState.refreshControls,
    switchTarget,
    setSwitchTarget,
    bridgeHost,
    bridgeToken,
    setBridgeToken,
    setShowBridge,
    setBridged,
  })

  const thoughtControl = thoughtLevelControl(controlsState.controls)
  const activeModeControl = modeControl(controlsState.controls)
  const liveControls = useMemo(() => liveControlValues(events.liveEvents, id), [events.liveEvents, id])
  const controlEffortOptions = liveControls.effortOptions ?? thoughtControl.options
  const controlModeOptions = liveControls.modeOptions ?? activeModeControl.options
  const slashState = useMemo(
    () => projectSlashState(events.liveEvents, controlsState.controls?.commands, harnessSlug, id),
    [controlsState.controls?.commands, harnessSlug, id, events.liveEvents],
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
  const currentMode = liveControls.mode ?? activeModeControl.current ?? controlsState.selectedMode ?? controlModeOptions[0]?.value ?? 'manual'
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

  return {
    ...events,
    draft,
    setDraft,
    preview,
    setPreview,
    notice,
    switchTarget,
    setSwitchTarget,
    showBridge,
    setShowBridge,
    showDetails,
    setShowDetails,
    modelControlSignal,
    workerInspectorId,
    setWorkerInspectorId,
    showJump,
    setShowJump,
    bridgeHost,
    setBridgeHost,
    bridgeToken,
    setBridgeToken,
    bridged,
    scrollRef,
    stickRef,
    prependHeightRef,
    saveScroll,
    openArtifact,
    openWorker,
    approvals,
    forms,
    turns,
    workers,
    workerRows,
    inspectedWorker,
    controlsState,
    actions,
    thoughtControl,
    liveControls,
    controlEffortOptions,
    controlModeOptions,
    slashState,
    searchSessionFiles,
    currentMode,
    builtinCommands,
    handleBuiltinCommand,
  }
}
