import type { ConversationActionContext } from '../conversationActionTypes'
import { useConversationDecisionActions } from './useConversationDecisionActions'
import { useConversationTurnActions } from './useConversationTurnActions'

export function useConversationActions(context: ConversationActionContext) {
  return { ...useConversationTurnActions(context), ...useConversationDecisionActions(context) }
}
