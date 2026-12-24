import type { ConversationActionContext } from '../conversationActionTypes'
import { useConversationDecisionActions } from './useConversationDecisionActions'
import { useConversationTurnActions } from './useConversationTurnActions'

export function useConversationActions(context: ConversationActionContext) {
  const turns = useConversationTurnActions(context)
  const decisions = useConversationDecisionActions(context)

  return {
    send: turns.send,
    closeChat: turns.closeChat,
    decidePermission: decisions.decidePermission,
    stopTurn: turns.stopTurn,
    switchHarness: turns.switchHarness,
    searchModels: decisions.searchModels,
    selectModel: decisions.selectModel,
    selectEffort: decisions.selectEffort,
    selectMode: decisions.selectMode,
    switchCloudTarget: turns.switchCloudTarget,
  }
}
