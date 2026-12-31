export type BoardPost = {
  number: number
  from: string
  to?: readonly string[]
  text: string
  posted_at_ms: number
}

export type StoredBoard = { name: string; members: readonly string[] }

export type BoardPage = { posts: readonly BoardPost[]; more?: number }

export type PostedToBoard = { finished?: readonly string[] }

export type BoardSource = {
  list: () => Promise<readonly StoredBoard[]>
  read: (board: string, after: number) => Promise<BoardPage>
}

export type PostToBoard = (
  board: string,
  text: string,
  to: readonly string[],
) => Promise<PostedToBoard>

export type SharedBoard = {
  name: string
  workers: readonly string[]
  posts: readonly BoardPost[]
  takesPosts: boolean
}

export const LEAD_ON_BOARD = 'lead'
export const USER_ON_BOARD = 'user'
