import { fetchWorkSnapshot, HostedError } from '../../../catalog/api'
import type { Ref } from '../conversationActionTypes'
import type { ConversationState } from '../useConversationState'
import { validBridgeSnapshot } from '../../../projection/conversationValidation'
import type { BridgeSnapshot, Conversation } from '../../../types'
import { STRINGS } from '../../../../strings'

type SnapshotRecoveryOptions = {
  kind: Conversation['kind']
  id: string
  attempted: Ref<boolean>
  signal: AbortSignal
  alive: () => boolean
  state: Pick<ConversationState, 'closedRef' | 'cursorRef' | 'timeline' | 'syncTimeline' | 'setEarlierHistoryUnavailable'>
  publish: (urgent?: boolean) => void
  markClosed: () => void
  failHistory: (message: string) => void
  catchingUp: () => boolean
}

export async function recoverConversationSnapshot({
  kind,
  id,
  attempted,
  signal,
  alive,
  state,
  publish,
  markClosed,
  failHistory,
  catchingUp,
}: SnapshotRecoveryOptions): Promise<boolean> {
  const { closedRef, cursorRef, timeline, syncTimeline, setEarlierHistoryUnavailable } = state
  if (kind !== 'work' || attempted.current) return false
  attempted.current = true
  let snapshot: BridgeSnapshot
  try {
    snapshot = await fetchWorkSnapshot(id, signal)
  } catch (error) {
    if (!alive() || closedRef.current) return false
    if (error instanceof HostedError && (error.status === 404 || error.status === 410)) markClosed()
    else failHistory(STRINGS.errors.hosted.verifyRemoteHistory)
    return false
  }
  if (!alive() || closedRef.current) return false
  if (!validBridgeSnapshot(snapshot, id) || snapshot.head < cursorRef.current) {
    failHistory(STRINGS.errors.hosted.verifyRemoteHistory)
    return false
  }
  const opened = timeline.open({
    version: snapshot.version,
    logical_session_id: snapshot.logical_session_id,
    head: snapshot.head,
    floor: snapshot.floor,
    before: null,
    state: snapshot.state,
    events: snapshot.events,
  })
  if (!opened) {
    failHistory(STRINGS.errors.hosted.verifyRemoteHistory)
    return false
  }
  syncTimeline()
  setEarlierHistoryUnavailable(snapshot.floor > 1)
  if (!catchingUp()) publish(true)
  return true
}
