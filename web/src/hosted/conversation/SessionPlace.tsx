import { FolderPlace } from '../../features/conversation/FolderPlace'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { STRINGS } from '../../strings'
import type { Conversation } from '../types'

export function SessionPlace({ selection, folder }: { selection: Conversation; folder: string }) {
  const offline = selection.offline === true
  return (
    <FolderPlace
      folder={folder}
      computer={selection.origin === 'hosted' ? STRINGS.sessions.hostedPlace : selection.computer}
      mark={
        <StatusDot
          state={offline ? 'offline' : 'online'}
          label={offline ? STRINGS.sessions.states.offline : STRINGS.sessions.online}
        />
      }
    />
  )
}
