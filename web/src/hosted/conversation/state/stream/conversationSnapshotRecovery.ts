import { STRINGS } from '../../../../strings'
import { fetchWorkSnapshot, HostedError } from '../../../catalog/api'
import { validBridgeSnapshot } from '../../../projection/conversationValidation'
import type { BridgeSnapshot, Conversation } from '../../../types'
import type { Ref } from '../conversationActionTypes'
import type { ConversationState } from '../useConversationState'

type SnapshotRecoveryOptions = {
  kind: Conversation['kind']
  id: string
  attempted: Ref<boolean>
  signal: AbortSignal
  alive: () => boolean
  state: Pick<
    ConversationState,
    'closedRef' | 'cursorRef' | 'timeline' | 'syncTimeline' | 'setEarlierHistoryUnavailable'
  >
  publish: (urgent?: boolean) => void
  markClosed: () => void
  failHistory: (message: string) => void
  catchingUp: () => boolean
}

function snapshotToHistoryPage(snapshot: BridgeSnapshot) {
  return {
    version: snapshot.version,
    logical_session_id: snapshot.logical_session_id,
    head: snapshot.head,
    floor: snapshot.floor,
    before: null,
    state: snapshot.state,
    events: snapshot.events,
  }
}

async function loadSnapshot(options: SnapshotRecoveryOptions): Promise<BridgeSnapshot | null> {
  const { id, signal, alive, state, markClosed, failHistory } = options
  try {
    return await fetchWorkSnapshot(id, signal)
  } catch (error) {
    if (!alive() || state.closedRef.current) return null
    const gone = error instanceof HostedError && (error.status === 404 || error.status === 410)
    if (gone) markClosed()
    else failHistory(STRINGS.errors.hosted.verifyRemoteHistory)
    return null
  }
}

export async function recoverConversationSnapshot(
  options: SnapshotRecoveryOptions,
): Promise<boolean> {
  const { kind, id, attempted, alive, state, publish, failHistory, catchingUp } = options
  if (kind !== 'work' || attempted.current) return false
  attempted.current = true
  const snapshot = await loadSnapshot(options)
  if (snapshot === null || !alive() || state.closedRef.current) return false
  const invalid = !validBridgeSnapshot(snapshot, id) || snapshot.head < state.cursorRef.current
  if (invalid || !state.timeline.open(snapshotToHistoryPage(snapshot))) {
    failHistory(STRINGS.errors.hosted.verifyRemoteHistory)
    return false
  }
  state.syncTimeline()
  state.setEarlierHistoryUnavailable(snapshot.floor > 1)
  if (!catchingUp()) publish(true)
  return true
}
