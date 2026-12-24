import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import { fetchSecretStatus, fetchWorkFiles } from '../catalog/api'
import type { Artifact } from '../artifacts/artifacts'
import { pendingForms } from '../projection/formProjection'
import { liveControlValues, modeControl, thoughtLevelControl } from '../controls/modelEffort'
import { pendingPermissions } from '../auth/permissions'
import { projectSecretTurns } from '../projection/turnProjection'
import type { Conversation as Selection } from '../types'
import { useConversation } from './state/useConversation'
import { useHosted } from '../auth/store'
import type { ComposerBuiltinCommand } from '../../features/conversation/composer/Composer'
import { draftKey, purgeDrafts, useDraft } from '../../features/conversation/useDraft'
import { projectSlashState } from '../../features/conversation/slashCommands'
import { useProjectedWorkers, useWorkerTreeRows } from '../../features/conversation/useProjectedWorkers'

const scrollPositions = new Map<string, number>()
const focusWanted = new Map<string, boolean>()

export function useHostedConversationView(selection: Selection, onClosed: (id: string) => void) {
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

  return {
    view,
    draftId,
    draft,
    setDraft,
    preview,
    setPreview,
    expiresAt,
    showSwitch,
    setShowSwitch,
    showDetails,
    setShowDetails,
    modelControlSignal,
    workerInspectorId,
    setWorkerInspectorId,
    targetHarness,
    setTargetHarness,
    scrollRef,
    stickRef,
    sentRef,
    prependHeightRef,
    showJump,
    setShowJump,
    onScroll,
    openArtifact,
    openWorker,
    interactive,
    approvals,
    forms,
    turns,
    activeTurn,
    effectiveControls,
    thoughtControl,
    liveControls,
    optimisticEffort,
    setOptimisticEffort,
    optimisticModel,
    setOptimisticModel,
    workers,
    workerRows,
    inspectedWorker,
    canSwitch,
    controlEffortOptions,
    slashState,
    canControlSession,
    controlModeOptions,
    supportsMode,
    optimisticMode,
    setOptimisticMode,
    currentMode,
    builtinCommands,
    handleBuiltinCommand,
    canSearchFiles,
    searchSessionFiles,
    submitSwitch,
  }
}
