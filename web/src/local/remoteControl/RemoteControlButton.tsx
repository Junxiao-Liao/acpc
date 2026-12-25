import { Smartphone } from 'lucide-react'

import { Button } from '../../interface/actions/Button'
import { CopyButton } from '../../interface/actions/CopyButton'
import { StatusDot } from '../../interface/feedback/StatusDot'
import { Popover } from '../../interface/overlays/Popover'
import { STRINGS } from '../../strings'
import { hostOf } from './remoteAccount'
import { shownState } from './remoteState'
import type { RemoteControl } from './useRemoteControl'

const TEXT = STRINGS.remoteControl

export function RemoteControlButton({ id, remote }: { id: string; remote: RemoteControl }) {
  const { status } = remote
  const { name, dot, open } = shownState(status)
  const content = (
    <>
      <span className="max-md:sr-only">{name}</span>
      {dot !== null && <StatusDot state={dot} />}
    </>
  )
  if (status === null || !open)
    return (
      <Button
        variant="ghost"
        size="small"
        icon={Smartphone}
        working={remote.connecting}
        onClick={() => void remote.start()}
      >
        {content}
      </Button>
    )
  return (
    <Popover
      align="end"
      label={TEXT.name}
      trigger={
        <Button variant="ghost" size="small" icon={Smartphone}>
          {content}
        </Button>
      }
    >
      <div className="flex items-center gap-1 pl-1">
        <a
          href={`${status.address}/#/session/${id}`}
          target="_blank"
          rel="noopener noreferrer"
          className="min-w-0 flex-1 truncate font-medium underline-offset-2 hover:underline"
        >
          {hostOf(status.address)}
        </a>
        <CopyButton label={TEXT.copyLink} text={`${status.address}/#/session/${id}`} />
      </div>
      <Button className="mt-3 w-full" onClick={remote.stop}>
        {TEXT.stop}
      </Button>
    </Popover>
  )
}
