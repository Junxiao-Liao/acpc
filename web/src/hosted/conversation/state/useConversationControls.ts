import { useCallback, useEffect } from 'react'
import { STRINGS } from '../../../strings'
import { fetchOlderPage, fetchSecretControls, HostedError } from '../../catalog/api'
import type { Conversation } from '../../types'
import { showEarlierHistory } from './stream/earlierHistory'
import type { ConversationState } from './useConversationState'

type ConversationControlsOptions = {
  kind: Conversation['kind']
  id: string
  state: ConversationState
  setIdentity: (identity: null) => void
}

async function loadOlderPage(
  { kind, id, state, setIdentity }: ConversationControlsOptions,
  before: number,
  signal: AbortSignal,
) {
  if (kind === 'secret') return
  state.setLoadingOlder(true)
  try {
    const page = await fetchOlderPage(kind, id, before, signal)
    if (signal.aborted) return
    const isGone = page.head < before - 1
    if (!isGone && !state.timeline.prepend(page))
      throw new Error(STRINGS.errors.hosted.loadOlderHistory)
    state.syncTimeline()
    showEarlierHistory(state, kind, isGone ? { floor: before, oldest: before } : page)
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
  const { floorRef, lifetimeRef, setSecretControls } = state

  const loadOlder = useCallback(() => {
    const signal = lifetimeRef.current?.signal
    const before = floorRef.current
    if (before <= 1 || signal === undefined || signal.aborted) return
    void loadOlderPage({ kind, id, state, setIdentity }, before, signal)
  }, [floorRef, id, kind, lifetimeRef, setIdentity, state])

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

  return { loadOlder, secretControls: state.secretControls }
}
