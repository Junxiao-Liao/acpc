import { useCallback, useEffect, useMemo, useState } from 'react'
import { useConversationParts } from '../../features/conversation/useConversationParts'
import { draftKey } from '../../features/conversation/useDraft'
import type { Harness } from '../api'
import { localQuestions } from './localQuestions'
import { useLocalConversationActions } from './useLocalConversationActions'
import { useLocalConversationControlView } from './useLocalConversationControlView'
import { useLocalConversationDecisions } from './useLocalConversationDecisions'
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
  const parts = useConversationParts({ ...events, conversationKey: draftId, id })
  const { draft, setDraft } = parts
  const [notice, setNotice] = useState('')
  const [showBridge, setShowBridge] = useState(false)
  const [modelControlSignal, setModelControlSignal] = useState(0)
  const [bridged, setBridged] = useState(false)
  const { approvals, forms } = useLocalConversationDecisions(active, id, events.liveEvents)
  const questions = useMemo(() => localQuestions(id), [id])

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
    ...parts,
    questions,
    notice,
    showBridge,
    setShowBridge,
    modelControlSignal,
    bridged,
    approvals,
    forms,
    controlsState,
    actions,
    ...controlView,
  }
}

export type LocalConversationState = ReturnType<typeof useLocalConversationView>
