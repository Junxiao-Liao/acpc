import { readIncrementally } from '../timeline/readIncrementally'
import { identifier, record } from '../timeline/values'
import type { SessionEvent } from '../types'
import type { BoardPost } from './boardTypes'

export type BoardContent = { members: readonly string[]; posts: readonly BoardPost[] }
export type BoardContents = ReadonlyMap<string, BoardContent>

const EMPTY: BoardContent = { members: [], posts: [] }

const isText = (value: unknown): value is string => typeof value === 'string'

function postIn(update: Record<string, unknown>): BoardPost | null {
  const { number, from, to, text, posted_at_ms } = update
  if (typeof number !== 'number' || typeof posted_at_ms !== 'number') return null
  if (!isText(from) || !isText(text)) return null
  return { number, from, to: Array.isArray(to) ? to.filter(isText) : [], text, posted_at_ms }
}

function contentAfter(before: BoardContent, update: Record<string, unknown>): BoardContent {
  const member = update.part === 'joined' ? identifier(update.member) : null
  if (member !== null) return { ...before, members: [...before.members, member] }
  const post = update.part === 'post' ? postIn(update) : null
  return post === null ? before : { ...before, posts: [...before.posts, post] }
}

function boardUpdate({ kind, update }: SessionEvent): Record<string, unknown> | null {
  if (kind !== 'orchestration_update') return null
  const fields = record(update)
  return fields?.sessionUpdate === 'board_update' ? fields : null
}

export const createBoardProjector = () =>
  readIncrementally<BoardContents>(() => {
    let boards: BoardContents = new Map()
    return {
      apply: (event) => {
        const update = boardUpdate(event)
        const name = identifier(update?.board)
        if (update === null || name === null) return
        boards = new Map(boards).set(name, contentAfter(boards.get(name) ?? EMPTY, update))
      },
      result: () => boards,
    }
  })

const orderOf = ({ posted_at_ms, number }: BoardPost): string => `${posted_at_ms}:${number}`

export function joinedContent(parts: readonly (BoardContent | undefined)[]): BoardContent {
  const known = parts.filter((part) => part !== undefined)
  const posts = new Map(
    known.flatMap((part) => part.posts).map((post) => [orderOf(post), post] as const),
  )
  return {
    members: [...new Set(known.flatMap(({ members }) => members))],
    posts: [...posts.values()].sort(
      (left, right) => left.posted_at_ms - right.posted_at_ms || left.number - right.number,
    ),
  }
}
