import { useCallback, useEffect, useMemo, useState } from 'react'

import type { Artifact } from '../../hosted/artifacts/artifacts'
import { projectSecretTurns } from '../../hosted/projection/turnProjection'
import { draftKey, useDraft } from '../../features/conversation/useDraft'
import { useProjectedWorkers, useWorkerTreeRows } from '../../features/conversation/useProjectedWorkers'
import type { Harness } from '../api'
import { useLocalConversationActions } from './useLocalConversationActions'
import { useLocalConversationControlView } from './useLocalConversationControlView'
import { useLocalConversationDecisions } from './useLocalConversationDecisions'
import { useLocalConversationScroll } from './useLocalConversationScroll'
import { useLocalEvents } from './useLocalEvents'
import { useLocalSessionControls } from './useLocalSessionControls'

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
  const [bridgeHost, setBridgeHost] = useState('')
  const [bridgeToken, setBridgeToken] = useState('')
  const [bridged, setBridged] = useState(false)
  const {
    showJump,
    setShowJump,
    scrollRef,
    stickRef,
    prependHeightRef,
    saveScroll,
  } = useLocalConversationScroll(draftId, events.ready, events.rows)
  const { approvals, forms } = useLocalConversationDecisions(active, id, events.liveEvents)
  const turns = useMemo(() => projectSecretTurns(events.liveEvents), [events.liveEvents])
  const workers = useProjectedWorkers(events.workerEvents)
  const workerRows = useWorkerTreeRows(workers, id)
  const inspectedWorker = workerInspectorId === null ? undefined : workers.find((worker) => worker.id === workerInspectorId)

  useEffect(() => {
    setWorkerInspectorId(null)
  }, [draftId])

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

  const openBridge = useCallback(() => setShowBridge(true), [])
  const controlView = useLocalConversationControlView({
    id,
    active,
    harnessSlug,
    liveEvents: events.liveEvents,
    controlsState,
    setModelControlSignal,
    openBridge,
    onResume,
  })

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
    ...controlView,
  }
}
