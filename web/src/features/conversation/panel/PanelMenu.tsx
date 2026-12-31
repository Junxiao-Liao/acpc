import { Users } from 'lucide-react'

import { MenuItem, MenuSeparator } from '../../../interface/overlays/Menu'
import { STRINGS } from '../../../strings'
import { useBoards } from '../boards/BoardsContext'
import { boardTitle, postCount } from '../boards/boardText'
import { useConversationContext } from '../ConversationContext'
import { type WorkerTreeRow, workerAsks, workerStateLabel } from '../workers'
import { WorkerMark } from '../workers/WorkerRow'

export function PanelMenu({
  current,
  rows,
  onOpenWorker,
  onOpenDetails,
}: {
  current: string
  rows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
  onOpenDetails: () => void
}) {
  const boards = useBoards()
  const { openBoard } = useConversationContext()
  return (
    <>
      {boards.map((board) => (
        <MenuItem
          key={board.name}
          icon={Users}
          current={board.name === current}
          detail={postCount(board)}
          onSelect={() => openBoard?.(board.name)}
        >
          {boardTitle(board.name)}
        </MenuItem>
      ))}
      {rows.map(({ id, worker }) => (
        <MenuItem
          key={id}
          leading={<WorkerMark status={worker.status} asks={workerAsks(worker)} />}
          current={id === current}
          detail={workerStateLabel(worker)}
          onSelect={() => onOpenWorker(id)}
        >
          {worker.title}
        </MenuItem>
      ))}
      <MenuSeparator />
      <MenuItem onSelect={onOpenDetails}>{STRINGS.chat.details.title}</MenuItem>
    </>
  )
}
