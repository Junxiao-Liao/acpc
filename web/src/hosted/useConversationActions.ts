import { useCallback } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import {
  cancelSecretTurn,
  cancelWorkTurn,
  closeSecret,
  closeWork,
  fetchAttempt,
  fetchEvents,
  resolveSecretPermission,
  resolveWorkPermission,
  searchSecretModels,
  searchWorkModels,
  setSecretEffort,
  setSecretMode,
  setSecretModel,
  setWorkEffort,
  setWorkMode,
  setWorkModel,
  submitCloud,
  submitSecret,
  submitWork,
  switchCloudChat,
  switchWorkHarness,
  HostedError,
} from './api'
import type { PermissionDecision } from './permissions'
import { useHosted } from './store'
import type { AttemptPreview, Conversation, ModelSearchResult, SessionEvent } from './types'
import { urgentEvent, validSessionEvent } from './conversationValidation'
import type { createTimeline } from '../features/conversation/timeline'
import { STRINGS } from '../strings'

type Ref<T> = { current: T }

type ActionContext = {
  kind: Conversation['kind']
  id: string
  closed: boolean
  closing: boolean
  previewStatus: AttemptPreview['status'] | null
  lifetimeRef: Ref<AbortController | null>
  readyRef: Ref<boolean>
  sendingRef: Ref<boolean>
  cursorRef: Ref<number>
  eventsRef: Ref<SessionEvent[]>
  promptRequestRef: Ref<{ text: string; id: string } | null>
  publishRef: Ref<(urgent?: boolean) => void>
  timeline: ReturnType<typeof createTimeline>
  setIdentity: (identity: null) => void
  setSending: Dispatch<SetStateAction<boolean>>
  setClosing: Dispatch<SetStateAction<boolean>>
  setNotice: Dispatch<SetStateAction<string | null>>
  setPreview: Dispatch<SetStateAction<AttemptPreview | null>>
  onClosed: (id: string) => void
}

export function useConversationActions({
  kind,
  id,
  closed,
  closing,
  previewStatus,
  lifetimeRef,
  readyRef,
  sendingRef,
  cursorRef,
  eventsRef,
  promptRequestRef,
  publishRef,
  timeline,
  setIdentity,
  setSending,
  setClosing,
  setNotice,
  setPreview,
  onClosed,
}: ActionContext) {
  const appendBatch = useCallback(
    (batch: SessionEvent[]) => {
      const completedTurns = new Set<string>()
      const accepted: SessionEvent[] = []
      let expected = cursorRef.current + 1
      for (const event of batch) {
        if (typeof event.turn_id === 'string' && (event.kind === 'prompt_finished' || event.kind === 'prompt_failed' || event.kind === 'prompt_cancelled')) {
          completedTurns.add(event.turn_id)
        }
        if (!validSessionEvent(id, event) || event.seq <= cursorRef.current) continue
        if (event.seq !== expected) break
        accepted.push(event)
        expected += 1
      }
      if (accepted.length > 0 && timeline.apply(accepted)) {
        const snapshot = timeline.snapshot()
        eventsRef.current = snapshot.events
        cursorRef.current = timeline.cursor()
        publishRef.current(accepted.some(urgentEvent))
      }
      if (completedTurns.size > 0) {
        setPreview((current) => current !== null && typeof current.turn_id === 'string' && completedTurns.has(current.turn_id) ? null : current)
      }
    },
    [id, timeline],
  )

  const reconcileCloudAttempt = useCallback(
    async (requestId: string, signal: AbortSignal): Promise<boolean> => {
      for (let attempt = 0; attempt < 12 && !signal.aborted; attempt += 1) {
        try {
          const state = await fetchAttempt(id, requestId, signal)
          if (signal.aborted) return false
          if (state.status === 'saved') {
            if (typeof state.turn_id === 'string' && eventsRef.current.some((event) => event.turn_id === state.turn_id)) {
              setPreview(null)
              return true
            }
            if (typeof state.head === 'number' && state.head > cursorRef.current) {
              const batch = await fetchEvents({ kind: 'cloud', id }, cursorRef.current, signal)
              if (signal.aborted) return false
              if (Array.isArray(batch)) appendBatch(batch)
            }
            if (typeof state.turn_id === 'string' && eventsRef.current.some((event) => event.turn_id === state.turn_id)) {
              setPreview(null)
              return true
            }
            setNotice(STRINGS.errors.hosted.verifySavedReply)
            return false
          }
          if (state.status === 'failed') {
            setPreview(state)
            setNotice(STRINGS.errors.hosted.turnFailedBeforeSaved)
            return false
          }
          if (state.status === 'unknown') {
            setPreview(state)
            setNotice(STRINGS.errors.hosted.sendOutcomeUnknown)
            return false
          }
          setPreview(state)
        } catch (error) {
          if (error instanceof HostedError && error.status === 404) break
        }
        await new Promise((resolve) => window.setTimeout(resolve, 500))
      }
      setNotice(STRINGS.errors.hosted.sendOutcomeUncertain)
      return false
    },
    [appendBatch, id],
  )

  const send = useCallback(
    async (text: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || !readyRef.current || sendingRef.current || closed) return false
      sendingRef.current = true
      setSending(true)
      try {
        if (kind === 'cloud') {
          const pending = promptRequestRef.current
          const requestId = pending !== null && pending.text === text && previewStatus !== 'failed' ? pending.id : crypto.randomUUID()
          promptRequestRef.current = { text, id: requestId }
          const batch = await submitCloud(id, text, cursorRef.current, requestId, signal)
          if (signal.aborted) return false
          if (Array.isArray(batch)) appendBatch(batch)
          promptRequestRef.current = null
        } else if (kind === 'work') {
          await submitWork(id, text, signal)
        } else {
          await submitSecret(id, text, signal)
        }
        if (signal.aborted) return false
        setNotice(null)
        return true
      } catch (error) {
        if (signal.aborted) return false
        if (kind === 'cloud' && promptRequestRef.current !== null) {
          const uncertain = !(error instanceof HostedError) || error.status >= 500 || error.status === 409
          if (uncertain && await reconcileCloudAttempt(promptRequestRef.current.id, signal)) {
            promptRequestRef.current = null
            return true
          }
        }
        if (error instanceof HostedError) {
          if (error.status === 401) setIdentity(null)
          else if (error.status === 409 && kind !== 'cloud') setNotice(STRINGS.errors.hosted.turnRunningOrChanged)
          else if (error.status === 409) setNotice((current) => current ?? STRINGS.errors.hosted.turnRunningOrChanged)
          else if (error.status === 413) setNotice(STRINGS.errors.hosted.messageExceedsCapacity)
          else if (error.status === 503) setNotice(STRINGS.errors.hosted.runtimeUnavailable)
          else if (!(error.status >= 500 && kind === 'cloud')) setNotice(STRINGS.errors.hosted.sendFailedDraftPreserved)
        } else if (kind !== 'cloud') {
          setNotice(STRINGS.errors.hosted.sendFailedDraftPreserved)
        }
        return false
      } finally {
        sendingRef.current = false
        if (!signal.aborted) setSending(false)
      }
    },
    [kind, id, setIdentity, closed, appendBatch, previewStatus],
  )

  const closeChat = useCallback(async () => {
    const signal = lifetimeRef.current?.signal
    if (signal === undefined || signal.aborted || (kind !== 'secret' && kind !== 'work') || closing) return
    setClosing(true)
    try {
      if (kind === 'work') await closeWork(id, signal)
      else await closeSecret(id, signal)
      if (!signal.aborted && useHosted.getState().active?.id === id) onClosed(id)
    } catch (error) {
      if (signal.aborted) return
      if (error instanceof HostedError && error.status === 404) {
        if (useHosted.getState().active?.id === id) onClosed(id)
      } else if (error instanceof HostedError && error.status === 401) {
        setIdentity(null)
      } else {
        setNotice(STRINGS.errors.hosted.closeFailed)
      }
    } finally {
      if (!signal.aborted) setClosing(false)
    }
  }, [kind, id, closing, onClosed, setIdentity])

  const decidePermission = useCallback(
    async (decisionId: string, decision: PermissionDecision): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || (kind !== 'secret' && kind !== 'work')) return false
      try {
        const { status } =
          kind === 'work'
            ? await resolveWorkPermission(id, decisionId, decision, signal)
            : await resolveSecretPermission(id, decisionId, decision, signal)
        if (signal.aborted) return false
        if (status === 'resolved' || status === 'already_resolved') return true
        setNotice(status === 'unknown' ? STRINGS.errors.hosted.approvalUnavailable : STRINGS.errors.hosted.approvalOptionRejected)
        return false
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 404 && useHosted.getState().active?.id === id) onClosed(id)
        else setNotice(STRINGS.errors.hosted.sendApprovalDecision)
        return false
      }
    },
    [closed, id, kind, onClosed, setIdentity],
  )

  const stopTurn = useCallback(
    async (turnId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || (kind !== 'secret' && kind !== 'work')) return false
      try {
        const { requested } =
          kind === 'work'
            ? await cancelWorkTurn(id, turnId, signal)
            : await cancelSecretTurn(id, turnId, signal)
        if (signal.aborted) return false
        if (requested === true) return true
        setNotice(STRINGS.errors.hosted.noStopRecorded)
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 404 && useHosted.getState().active?.id === id) onClosed(id)
        else setNotice(STRINGS.errors.hosted.stopReply)
      }
      return false
    },
    [closed, id, kind, onClosed, setIdentity],
  )

  const switchHarness = useCallback(
    async (harness: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed) return false
      try {
        if (kind === 'cloud') {
          setNotice(STRINGS.errors.hosted.cloudHarnessSwitchingUnavailable)
          return false
        }
        if (kind === 'work') {
          await switchWorkHarness(id, harness, signal)
          setNotice(STRINGS.chat.conversation.switchedHarness(harness))
          return true
        }
        return false
      } catch {
        if (!signal.aborted) setNotice(STRINGS.errors.hosted.switchHarnessNow)
        return false
      }
    },
    [closed, id, kind, appendBatch],
  )

  const switchCloudTarget = useCallback(
    async (harness: string, model: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || kind !== 'cloud' || sendingRef.current || previewStatus === 'starting' || previewStatus === 'compacting' || previewStatus === 'generating' || previewStatus === 'saving') return false
      try {
        await switchCloudChat(id, harness, model, signal)
        if (!signal.aborted) setNotice(STRINGS.chat.conversation.savedTargetSwitched(harness, model))
        return !signal.aborted
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 409) setNotice(STRINGS.errors.hosted.switchHarnessTurnOrTarget)
        else if (error instanceof HostedError && error.status === 413) setNotice(STRINGS.errors.hosted.switchTargetCapacity)
        else setNotice(STRINGS.errors.hosted.switchSavedChatTarget)
        return false
      }
    },
    [closed, id, kind, previewStatus, setIdentity],
  )


  const searchModels = useCallback(
    async (query: string): Promise<ModelSearchResult> => {
      const signal = lifetimeRef.current?.signal
      if (kind === 'work') return searchWorkModels(id, query, signal)
      if (kind === 'secret') return searchSecretModels(id, query, signal)
      return {
        guidance: STRINGS.errors.hosted.noModelsReported,
        matches: [],
        total_available: 0,
      }
    },
    [id, kind],
  )

  const selectModel = useCallback(
    async (modelId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || (kind !== 'work' && kind !== 'secret')) return false
      try {
        if (kind === 'secret') await setSecretModel(id, modelId, signal)
        else await setWorkModel(id, modelId, signal)
        setNotice(STRINGS.chat.conversation.modelSwitched(modelId))
        return true
      } catch {
        if (!signal.aborted) setNotice(STRINGS.errors.hosted.changeModelNow)
        return false
      }
    },
    [id, kind],
  )

  const selectEffort = useCallback(
    async (thoughtLevel: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || (kind !== 'work' && kind !== 'secret')) return false
      try {
        if (kind === 'secret') await setSecretEffort(id, thoughtLevel, signal)
        else await setWorkEffort(id, thoughtLevel, signal)
        setNotice(STRINGS.chat.conversation.effortSwitched(thoughtLevel))
        return true
      } catch {
        if (!signal.aborted) setNotice(STRINGS.errors.hosted.changeEffortNow)
        return false
      }
    },
    [id, kind],
  )

  const selectMode = useCallback(
    async (modeId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || (kind !== 'work' && kind !== 'secret')) return false
      try {
        if (kind === 'secret') await setSecretMode(id, modeId, signal)
        else await setWorkMode(id, modeId, signal)
        setNotice(STRINGS.chat.conversation.executionModeSwitched(modeId))
        return true
      } catch {
        if (!signal.aborted) setNotice(STRINGS.errors.hosted.changeExecutionModeNow)
        return false
      }
    },
    [id, kind],
  )

  return {
    send,
    closeChat,
    decidePermission,
    stopTurn,
    switchHarness,
    searchModels,
    selectModel,
    selectEffort,
    selectMode,
    switchCloudTarget,
  }
}
