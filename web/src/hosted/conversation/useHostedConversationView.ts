import type { FormEvent } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { draftKey, useDraft } from '../../features/conversation/useDraft'
import {
  useProjectedWorkers,
  useWorkerTreeRows,
} from '../../features/conversation/useProjectedWorkers'
import type { Artifact } from '../artifacts/artifacts'
import { useHosted } from '../auth/store'
import type { Conversation as Selection } from '../types'
import { useConversation } from './state/useConversation'
import { useHostedControlView } from './useHostedControlView'
import { useHostedConversationDecisions } from './useHostedConversationDecisions'
import { useHostedConversationScroll } from './useHostedConversationScroll'
import { useHostedSecretExpiry } from './useHostedSecretExpiry'

export function useHostedConversationView(selection: Selection, onClosed: (id: string) => void) {
  const view = useConversation(selection, onClosed)
  const identity = useHosted((state) => state.identity)
  const draftId = draftKey(identity?.email ?? 'hosted', selection.kind, selection.id)
  const [draft, setDraft] = useDraft(draftId)
  const [preview, setPreview] = useState<Artifact | null>(null)
  const [showSwitch, setShowSwitch] = useState(false)
  const [showDetails, setShowDetails] = useState(false)
  const [modelControlSignal, setModelControlSignal] = useState(0)
  const [workerInspectorId, setWorkerInspectorId] = useState<string | null>(null)
  const [targetHarness, setTargetHarness] = useState('')
  const scroll = useHostedConversationScroll(draftId, view.ready, view.rows, view.preview)
  const expiresAt = useHostedSecretExpiry({ selection, identityEmail: identity?.email, onClosed })

  const lastResetKeyRef = useRef(draftId)
  useEffect(() => {
    if (lastResetKeyRef.current === draftId) return
    lastResetKeyRef.current = draftId
    setPreview(null)
    setShowSwitch(false)
    setShowDetails(false)
    setWorkerInspectorId(null)
    setTargetHarness('')
  }, [draftId])

  useEffect(() => {
    if (view.closed) setPreview(null)
  }, [view.closed])

  const openArtifact = useCallback((artifact: Artifact) => {
    setShowDetails(false)
    setPreview(artifact)
  }, [])

  const openWorker = useCallback((workerId: string) => {
    setShowDetails(false)
    setWorkerInspectorId(workerId)
  }, [])

  const interactive = (selection.kind === 'secret' || selection.kind === 'work') && !view.closed
  const decisions = useHostedConversationDecisions(interactive, view.liveEvents)
  const workers = useProjectedWorkers(view.workerEvents)
  const workerRows = useWorkerTreeRows(workers, selection.id)
  const inspectedWorker =
    workerInspectorId === null
      ? undefined
      : workers.find((worker) => worker.id === workerInspectorId)
  const canSwitch = selection.kind === 'work' && selection.origin === 'local'
  const controls = useHostedControlView({
    selection,
    closed: view.closed,
    liveEvents: view.liveEvents,
    secretControls: view.secretControls,
    setModelControlSignal,
  })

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
    ...scroll,
    openArtifact,
    openWorker,
    interactive,
    ...decisions,
    workers,
    workerRows,
    inspectedWorker,
    canSwitch,
    ...controls,
    submitSwitch,
  }
}
