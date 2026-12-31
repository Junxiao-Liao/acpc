import { createContext, useContext } from 'react'

import type { Artifact } from '../artifacts/artifacts'
import type { ResearchRequest } from './research/researchTypes'
import type { StopTurn } from './useStopTurn'

export type ConversationActionsValue = {
  folder?: string
  openWorker?: (workerId: string) => void
  openBoard?: (name: string) => void
  preview?: (artifact: Artifact) => void
  openResearch?: (turnId: string) => void
  openReport?: (turnId: string) => void
  sendAgain?: (text: string, research?: ResearchRequest) => void
  turn?: StopTurn
  changeModel?: () => void
  signInAddress?: string
}

export const ConversationContext = createContext<ConversationActionsValue>({})

export const useConversationContext = (): ConversationActionsValue =>
  useContext(ConversationContext)
