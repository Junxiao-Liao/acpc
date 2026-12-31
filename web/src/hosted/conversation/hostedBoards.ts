import type { BoardSource, PostToBoard } from '../../features/conversation/boards/boardTypes'
import { STRINGS } from '../../strings'
import { failureWithReason } from '../catalog/api'
import { listWorkBoards, postToWorkBoard, readWorkBoard } from '../catalog/api/boards'

export const hostedBoards = (id: string): BoardSource => ({
  list: () => listWorkBoards(id),
  read: (board, after) => readWorkBoard(id, board, after),
})

export const postToHostedBoard =
  (id: string): PostToBoard =>
  async (board, text, to) => {
    try {
      return await postToWorkBoard(id, board, text, to)
    } catch (error) {
      throw new Error(failureWithReason(STRINGS.boards.notPosted, error))
    }
  }
