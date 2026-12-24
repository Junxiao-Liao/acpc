import { useCallback, useEffect } from 'react'
import { STRINGS } from '../../../strings'
import { fetchCloudHistory, fetchSecretControls, HostedError } from '../../catalog/api'
import { validHistoryPage } from '../../projection/conversationValidation'
import type { Conversation } from '../../types'
import type { ConversationState } from './useConversationState'

type ConversationControlsOptions = {
  kind: Conversation['kind']
  id: string
  state: ConversationState
  setIdentity: (identity: null) => void
}

async function fetchOlderCloudPage(
  id: string,
  before: number,
  signal: AbortSignal,
  state: ConversationState,
  setIdentity: (identity: null) => void,
) {
  try {
    const page = await fetchCloudHistory(id, before, signal)
    if (signal.aborted) return
    const valid = validHistoryPage(page, id) && page.before === before && page.head === before - 1
    if (!valid || !state.timeline.prepend(page)) {
      state.setNotice(STRINGS.errors.hosted.verifyOlderConversationHistory)
      return
    }
    state.syncTimeline()
    state.setCanLoadOlder(page.floor > 1)
    state.publishRef.current(true)
  } catch (error) {
    if (signal.aborted) return
    if (error instanceof HostedError && error.status === 401) setIdentity(null)
    else state.setNotice(STRINGS.errors.hosted.loadOlderHistory)
  } finally {
    if (!signal.aborted) state.setLoadingOlder(false)
  }
}

export function useConversationControls({
  kind,
  id,
  state,
  setIdentity,
}: ConversationControlsOptions) {
  const {
    floorRef,
    lifetimeRef,
    publishRef,
    timeline,
    syncTimeline,
    setCanLoadOlder,
    setLoadingOlder,
    setSecretControls,
  } = state

  const loadOlder = useCallback(() => {
    const signal = lifetimeRef.current?.signal
    const before = floorRef.current
    if (kind !== 'cloud' || before <= 1 || signal === undefined || signal.aborted) return
    setLoadingOlder(true)
    void fetchOlderCloudPage(id, before, signal, state, setIdentity)
  }, [floorRef, id, kind, lifetimeRef, setIdentity, setLoadingOlder, state])

  const returnToLatest = useCallback(() => {
    timeline.showLatest()
    syncTimeline()
    setCanLoadOlder(timeline.snapshot().floor > 1)
    publishRef.current(true)
  }, [publishRef, setCanLoadOlder, syncTimeline, timeline])

  useEffect(() => {
    if (kind !== 'secret') {
      setSecretControls(null)
      return
    }
    const controller = new AbortController()
    void fetchSecretControls(id, controller.signal).then(
      (controls) => {
        if (!controller.signal.aborted) setSecretControls(controls)
      },
      () => {},
    )
    return () => controller.abort()
  }, [id, kind, setSecretControls])

  return { loadOlder, returnToLatest, secretControls: state.secretControls }
}
