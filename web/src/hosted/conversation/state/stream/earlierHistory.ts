import type { Conversation, HistoryPage } from '../../../types'
import type { ConversationState } from '../useConversationState'

type EarlierState = Pick<ConversationState, 'setCanLoadOlder' | 'setEarlierHistoryUnavailable'>

export function showEarlierHistory(
  { setCanLoadOlder, setEarlierHistoryUnavailable }: EarlierState,
  kind: Conversation['kind'],
  { floor, oldest = kind === 'cloud' ? 1 : floor }: Pick<HistoryPage, 'floor' | 'oldest'>,
) {
  setCanLoadOlder(floor > oldest)
  setEarlierHistoryUnavailable(floor <= oldest && oldest > 1)
}
