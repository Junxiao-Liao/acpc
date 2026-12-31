import { Users } from 'lucide-react'

import { StatusDot } from '../../../interface/feedback/StatusDot'
import { Icon } from '../../../interface/Icon'
import { ListRow } from '../../../interface/layout/ListRow'
import { useConversationContext } from '../ConversationContext'
import { useWorkers } from '../workers/WorkersContext'
import { boardCounts, boardState, boardTitle } from './boardText'
import type { SharedBoard } from './boardTypes'

export function BoardRow({ board }: { board: SharedBoard }) {
  const { openBoard } = useConversationContext()
  const state = boardState(useWorkers(), board)
  return (
    <ListRow
      title={boardTitle(board.name)}
      leading={<Icon icon={Users} className="text-text-secondary" />}
      trailing={
        <span className="flex shrink-0 items-center gap-2 text-meta text-text-tertiary tabular-nums">
          {boardCounts(board)}
          {state !== null && <StatusDot state={state} />}
        </span>
      }
      onSelect={() => openBoard?.(board.name)}
    />
  )
}
