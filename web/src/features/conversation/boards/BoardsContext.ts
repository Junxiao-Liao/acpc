import { createContext, useContext } from 'react'

import type { PostToBoard, SharedBoard } from './boardTypes'

export type BoardsState = {
  boards: readonly SharedBoard[]
  leadWorks: boolean
  conversationKey: string
  post?: PostToBoard
}

export const BoardsContext = createContext<BoardsState>({
  boards: [],
  leadWorks: false,
  conversationKey: '',
})

export const useBoardsState = (): BoardsState => useContext(BoardsContext)

export const useBoards = (): readonly SharedBoard[] => useBoardsState().boards

export const useBoardOfWorker = (workerId: string): SharedBoard | undefined =>
  useBoards().find(({ workers }) => workers.includes(workerId))
