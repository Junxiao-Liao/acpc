import { useCallback, useEffect, useMemo, useState } from 'react'
import { useConversationPanel } from '../../features/conversation/panel/useConversationPanel'
import { draftKey, useDraft } from '../../features/conversation/useDraft'
import {
  useProjectedWorkers,
  useWorkerTreeRows,
} from '../../features/conversation/useProjectedWorkers'
import { projectSecretTurns } from '../../hosted/projection/turnProjection'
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

export function useLocalConversationView({
  id,
  active,
  busy,
  harnessSlug,
  harnesses,
  onResume,
}: LocalConversationViewOptions) {
  const events = useLocalEvents(id)
  const draftId = draftKey('local', 'session', id)
  const [draft, setDraft] = useDraft(draftId)
  const panel = useConversationPanel(draftId)
  const [notice, setNotice] = useState('')
  const [showBridge, setShowBridge] = useState(false)
  const [modelControlSignal, setModelControlSignal] = useState(0)
  const [bridged, setBridged] = useState(false)
  const { showJump, setShowJump, scrollRef, stickRef, prependHeightRef, saveScroll } =
    useLocalConversationScroll(draftId, events.ready, events.rows)
  const { approvals, forms } = useLocalConversationDecisions(active, id, events.liveEvents)
  const turns = useMemo(() => projectSecretTurns(events.liveEvents), [events.liveEvents])
  const workers = useProjectedWorkers(events.workerEvents)
  const workerRows = useWorkerTreeRows(workers, id)

  useEffect(() => {
    const api = window.acpcLocal
    if (api === undefined || !active) {
      setBridged(false)
      return
    }
    let cancelled = false
    void api
      .bridgeStatus(id)
      .then((value) => {
        if (!cancelled) setBridged(value === true)
      })
      .catch(() => {})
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
    harnessSlug,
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
    panel,
    notice,
    showBridge,
    setShowBridge,
    modelControlSignal,
    showJump,
    setShowJump,
    bridged,
    scrollRef,
    stickRef,
    prependHeightRef,
    saveScroll,
    approvals,
    forms,
    turns,
    workers,
    workerRows,
    controlsState,
    actions,
    ...controlView,
  }
}
