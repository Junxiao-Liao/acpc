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
  listCloudResearch,
  searchSecretModels,
  searchWorkModels,
  setSecretEffort,
  setSecretMode,
  setSecretModel,
  setWorkEffort,
  setWorkMode,
  setWorkModel,
  submitCloud,
  submitCloudResearch,
  submitSecret,
  submitWork,
  switchCloudChat,
  switchWorkHarness,
  HostedError,
} from './api'
import type { PermissionDecision } from './permissions'
import { useHosted } from './store'
import type { AttemptPreview, Conversation, ModelSearchResult, ResearchDepth, ResearchEvidence, SessionEvent } from './types'
import { urgentEvent, validSessionEvent } from './conversationValidation'
import type { createTimeline } from '../features/conversation/timeline'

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
  researchRequestRef: Ref<{ text: string; depth: ResearchDepth; id: string } | null>
  publishRef: Ref<(urgent?: boolean) => void>
  timeline: ReturnType<typeof createTimeline>
  setIdentity: (identity: null) => void
  setSending: Dispatch<SetStateAction<boolean>>
  setClosing: Dispatch<SetStateAction<boolean>>
  setNotice: Dispatch<SetStateAction<string | null>>
  setPreview: Dispatch<SetStateAction<AttemptPreview | null>>
  setResearchEvidence: Dispatch<SetStateAction<ResearchEvidence[]>>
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
  researchRequestRef,
  publishRef,
  timeline,
  setIdentity,
  setSending,
  setClosing,
  setNotice,
  setPreview,
  setResearchEvidence,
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
            setNotice('The reply was saved, but the latest history could not be verified. Reload the conversation before retrying.')
            return false
          }
          if (state.status === 'failed') {
            setPreview(state)
            setNotice('The turn failed before it was saved. Edit or send the preserved draft again.')
            return false
          }
          if (state.status === 'unknown') {
            setPreview(state)
            setNotice('The send outcome is unknown. Reload the conversation and verify the latest reply before trying again.')
            return false
          }
          setPreview(state)
        } catch (error) {
          if (error instanceof HostedError && error.status === 404) break
        }
        await new Promise((resolve) => window.setTimeout(resolve, 500))
      }
      setNotice('The send outcome is uncertain. Reload the conversation and verify the latest reply before trying again.')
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
          else if (error.status === 409 && kind !== 'cloud') setNotice('Another turn is running or the conversation changed. Wait for the latest reply, then try again.')
          else if (error.status === 409) setNotice((current) => current ?? 'Another turn is running or the conversation changed. Wait for the latest reply, then try again.')
          else if (error.status === 413) setNotice('The message or saved context exceeds the configured model capacity. Shorten it, then try again.')
          else if (error.status === 503) setNotice('Hosted runtime unavailable. Check the host capacity configuration.')
          else if (!(error.status >= 500 && kind === 'cloud')) setNotice('Send failed. The draft is preserved.')
        } else if (kind !== 'cloud') {
          setNotice('Send failed. The draft is preserved.')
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
        setNotice('Close failed.')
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
        setNotice(status === 'unknown' ? 'This approval is no longer available.' : 'This approval option was not accepted.')
        return false
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 404 && useHosted.getState().active?.id === id) onClosed(id)
        else setNotice('Could not send the approval decision.')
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
        setNotice('No stop was recorded for this reply.')
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 404 && useHosted.getState().active?.id === id) onClosed(id)
        else setNotice('Could not stop the reply.')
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
          setNotice('Cloud harness switching is unavailable.')
          return false
        }
        if (kind === 'work') {
          await switchWorkHarness(id, harness, signal)
          setNotice(`Switched harness to ${harness}.`)
          return true
        }
        return false
      } catch {
        if (!signal.aborted) setNotice('Could not switch harness right now.')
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
        if (!signal.aborted) setNotice(`Saved chat target switched to ${harness} / ${model}.`)
        return !signal.aborted
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 409) setNotice('Could not switch while another turn is running or the requested target is unavailable.')
        else if (error instanceof HostedError && error.status === 413) setNotice('Hosted chat capacity is not configured for that target.')
        else setNotice('Could not switch the saved chat target. The previous target remains selected.')
        return false
      }
    },
    [closed, id, kind, previewStatus, setIdentity],
  )

  const runResearch = useCallback(
    async (topic: string, depth: ResearchDepth): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed) return false
      if (kind !== 'cloud') {
        return send(`/research --depth ${depth} ${topic}`)
      }
      sendingRef.current = true
      setSending(true)
      try {
        const pending = researchRequestRef.current
        const requestId = pending !== null && pending.text === topic && pending.depth === depth && previewStatus !== 'failed' ? pending.id : crypto.randomUUID()
        researchRequestRef.current = { text: topic, depth, id: requestId }
        const { events: batch, evidence } = await submitCloudResearch(id, topic, depth, cursorRef.current, requestId, signal)
        if (signal.aborted) return false
        if (Array.isArray(batch)) appendBatch(batch)
        if (evidence) setResearchEvidence((prev) => prev.some((item) => item.id === evidence.id) ? prev : [evidence, ...prev])
        researchRequestRef.current = null
        setNotice(null)
        return true
      } catch (error) {
        if (!signal.aborted && kind === 'cloud' && researchRequestRef.current !== null) {
          const uncertain = !(error instanceof HostedError) || error.status >= 500 || error.status === 409
          if (uncertain && await reconcileCloudAttempt(researchRequestRef.current.id, signal)) {
            researchRequestRef.current = null
            void listCloudResearch(id, signal).then((items) => {
              if (!signal.aborted && Array.isArray(items)) setResearchEvidence(items)
            }).catch(() => {})
            return true
          }
        }
        if (!signal.aborted) setNotice((current) => current ?? 'Research run failed or is unavailable on this host. The input is preserved.')
        return false
      } finally {
        sendingRef.current = false
        if (!signal.aborted) setSending(false)
      }
    },
    [closed, id, kind, send, appendBatch, reconcileCloudAttempt, previewStatus],
  )

  const searchModels = useCallback(
    async (query: string): Promise<ModelSearchResult> => {
      const signal = lifetimeRef.current?.signal
      if (kind === 'work') return searchWorkModels(id, query, signal)
      if (kind === 'secret') return searchSecretModels(id, query, signal)
      return {
        guidance: 'No models reported for this session.',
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
        setNotice(`Model switched to ${modelId}.`)
        return true
      } catch {
        if (!signal.aborted) setNotice('Could not change model right now.')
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
        setNotice(`Effort switched to ${thoughtLevel}.`)
        return true
      } catch {
        if (!signal.aborted) setNotice('Could not change effort right now.')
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
        setNotice(`Execution mode switched to ${modeId}.`)
        return true
      } catch {
        if (!signal.aborted) setNotice('Could not change execution mode right now.')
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
    runResearch,
    searchModels,
    selectModel,
    selectEffort,
    selectMode,
    switchCloudTarget,
  }
}
