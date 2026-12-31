import { useCallback } from 'react'

import type { BoardSource, PostToBoard } from '../../features/conversation/boards/boardTypes'
import { STRINGS } from '../../strings'
import { type Continued, requireData, requireSuccess } from '../api'

export function localBoards(id: string): BoardSource | undefined {
  const { boards, readBoard } = window.acpcLocal ?? {}
  if (boards === undefined || readBoard === undefined) return undefined
  return {
    list: async () => requireData(requireSuccess(await boards(id))),
    read: async (board, after) => requireData(requireSuccess(await readBoard(id, board, after))),
  }
}

export function useLocalBoardPosts({
  id,
  active,
  onResume,
}: {
  id: string
  active: boolean
  onResume: () => Promise<Continued>
}): PostToBoard {
  return useCallback(
    async (board, text, to) => {
      const post = window.acpcLocal?.postToBoard
      if (post === undefined) throw new Error(STRINGS.boards.notPosted)
      if (!active && (await onResume()) !== 'here')
        throw new Error(STRINGS.errors.local.resumeSavedSessionDraftPreserved)
      return requireData(requireSuccess(await post(id, board, text, to)))
    },
    [id, active, onResume],
  )
}
