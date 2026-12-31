import type {
  BoardPage,
  PostedToBoard,
  StoredBoard,
} from '../../../features/conversation/boards/boardTypes'
import { request } from './client'

const boardsOf = (id: string): string => `/api/works/${encodeURIComponent(id)}/boards`

const postsOf = (id: string, board: string): string =>
  `${boardsOf(id)}/${encodeURIComponent(board)}/posts`

export const listWorkBoards = (id: string): Promise<StoredBoard[]> => request(boardsOf(id))

export const readWorkBoard = (id: string, board: string, after: number): Promise<BoardPage> =>
  request(`${postsOf(id, board)}?after=${after}`)

export const postToWorkBoard = (
  id: string,
  board: string,
  text: string,
  to: readonly string[],
): Promise<PostedToBoard> => request(postsOf(id, board), { method: 'POST', body: { text, to } })
