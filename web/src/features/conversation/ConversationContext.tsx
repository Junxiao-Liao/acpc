import { createContext, useContext } from 'react'

import type { Artifact } from '../../hosted/artifacts/artifacts'

export type ConversationActionsValue = {
  folder?: string
  openWorker?: (workerId: string) => void
  preview?: (artifact: Artifact) => void
  sendAgain?: (text: string) => void
  changeModel?: () => void
  signInAddress?: string
}

export const ConversationContext = createContext<ConversationActionsValue>({})

export const useConversationContext = (): ConversationActionsValue =>
  useContext(ConversationContext)
