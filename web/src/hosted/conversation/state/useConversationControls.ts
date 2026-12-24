import { useCallback, useEffect } from 'react'

import { fetchCloudHistory, fetchSecretControls, HostedError } from '../../catalog/api'
import type { ConversationState } from './useConversationState'
import type { Conversation } from '../../types'
import { validHistoryPage } from '../../projection/conversationValidation'
import { STRINGS } from '../../../strings'

type ConversationControlsOptions = {
  kind: Conversation['kind']
  id: string
  state: ConversationState
  setIdentity: (identity: null) => void
}

export function useConversationControls({ kind, id, state, setIdentity }: ConversationControlsOptions) {
  const {
    floorRef,
    lifetimeRef,
    publishRef,
    timeline,
    syncTimeline,
    setCanLoadOlder,
    setLoadingOlder,
    setNotice,
    setSecretControls,
  } = state

  const loadOlder = useCallback(() => {
    const signal = lifetimeRef.current?.signal
    const before = floorRef.current
    if (kind !== 'cloud' || before <= 1 || signal === undefined || signal.aborted) return
    setLoadingOlder(true)
    void (async () => {
      try {
        const page = await fetchCloudHistory(id, before, signal)
        if (signal.aborted) return
        if (!validHistoryPage(page, id) || page.before !== before || page.head !== before - 1) {
          setNotice(STRINGS.errors.hosted.verifyOlderConversationHistory)
          return
        }
        if (!timeline.prepend(page)) {
          setNotice(STRINGS.errors.hosted.verifyOlderConversationHistory)
          return
        }
        syncTimeline()
        setCanLoadOlder(page.floor > 1)
        publishRef.current(true)
      } catch (error) {
        if (signal.aborted) return
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else setNotice(STRINGS.errors.hosted.loadOlderHistory)
      } finally {
        if (!signal.aborted) setLoadingOlder(false)
      }
    })()
  }, [floorRef, id, kind, lifetimeRef, publishRef, setCanLoadOlder, setIdentity, setLoadingOlder, setNotice, syncTimeline, timeline])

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
