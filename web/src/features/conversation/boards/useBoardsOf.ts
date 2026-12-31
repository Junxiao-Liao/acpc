import { useMemo, useState } from 'react'

import type { SessionEvent } from '../types'
import type { BoardsState } from './BoardsContext'
import { createBoardProjector, joinedContent } from './boardProjection'
import {
  type BoardSource,
  LEAD_ON_BOARD,
  type PostToBoard,
  type SharedBoard,
  USER_ON_BOARD,
} from './boardTypes'
import { useStoredBoards } from './useStoredBoards'

const isWorker = (member: string): boolean => member !== LEAD_ON_BOARD && member !== USER_ON_BOARD

export function useBoardsOf({
  conversationKey,
  events,
  everythingLoaded,
  source,
  post,
  leadWorks,
}: {
  conversationKey: string
  events: readonly SessionEvent[]
  everythingLoaded: boolean
  source: BoardSource | undefined
  post: PostToBoard | undefined
  leadWorks: boolean
}): BoardsState {
  const [boardsIn] = useState(createBoardProjector)
  const seen = boardsIn(events)
  const needed = seen.size > 0 || !everythingLoaded
  const stored = useStoredBoards(needed ? source : undefined, [...seen.keys()])
  const boards = useMemo((): readonly SharedBoard[] => {
    const names = [...new Set([...(stored?.keys() ?? []), ...seen.keys()])]
    return names.map((name) => {
      const { members, posts } = joinedContent([stored?.get(name), seen.get(name)])
      return {
        name,
        posts,
        workers: members.filter(isWorker),
        takesPosts: stored?.has(name) === true,
      }
    })
  }, [stored, seen])
  return useMemo(
    () => ({ boards, leadWorks, conversationKey, post }),
    [boards, leadWorks, conversationKey, post],
  )
}
