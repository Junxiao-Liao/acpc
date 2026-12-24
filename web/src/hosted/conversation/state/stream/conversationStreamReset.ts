import type { ConversationState } from '../useConversationState'

type StreamResetState = Pick<
  ConversationState,
  | 'lifetimeRef'
  | 'eventsRef'
  | 'cursorRef'
  | 'floorRef'
  | 'readyRef'
  | 'closedRef'
  | 'probeRef'
  | 'previewReconcileRef'
  | 'promptRequestRef'
  | 'setEvents'
  | 'setControlEvents'
  | 'setWorkerEvents'
  | 'setRows'
  | 'setReady'
  | 'setNotice'
  | 'setClosed'
  | 'setPreview'
  | 'setEarlierHistoryUnavailable'
  | 'setCanLoadOlder'
  | 'setLoadingOlder'
>

export function resetConversationStreamState(state: StreamResetState, controller: AbortController) {
  state.lifetimeRef.current = controller
  state.eventsRef.current = []
  state.cursorRef.current = 0
  state.floorRef.current = 1
  state.readyRef.current = false
  state.closedRef.current = false
  state.probeRef.current = { at: 0, active: false }
  state.previewReconcileRef.current.clear()
  state.promptRequestRef.current = null
  state.setEvents([])
  state.setControlEvents([])
  state.setWorkerEvents([])
  state.setRows([])
  state.setReady(false)
  state.setNotice(null)
  state.setClosed(false)
  state.setPreview(null)
  state.setEarlierHistoryUnavailable(false)
  state.setCanLoadOlder(false)
  state.setLoadingOlder(false)
}
