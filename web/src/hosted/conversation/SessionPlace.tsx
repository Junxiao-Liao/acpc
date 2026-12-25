import { folderName } from '../../features/navigation/folderName'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { joinParts, STRINGS } from '../../strings'
import type { Conversation } from '../types'

export function SessionPlace({ selection }: { selection: Conversation }) {
  if (selection.kind !== 'work' || selection.cwd === undefined) return null
  const offline = selection.offline === true
  const computer = selection.origin === 'hosted' ? STRINGS.sessions.hostedPlace : selection.computer
  return (
    <span className="flex min-w-0 items-center gap-1.5 text-meta text-text-tertiary">
      <StatusDot
        state={offline ? 'offline' : 'online'}
        label={offline ? STRINGS.sessions.states.offline : STRINGS.sessions.online}
      />
      <span className="truncate" title={selection.cwd}>
        {joinParts([computer, folderName(selection.cwd)])}
      </span>
    </span>
  )
}
