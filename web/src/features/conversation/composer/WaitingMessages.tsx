import { CornerDownRight, Pencil, Telescope, X } from 'lucide-react'
import { useState } from 'react'

import { IconButton } from '../../../interface/actions/IconButton'
import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import type { WaitingMessage } from '../timeline/turnState'

const TEXT = STRINGS.chat.composer

export type WithdrawMessage = (turnId: string) => Promise<boolean>

function WaitingRow({
  message,
  withdraw,
  onEdit,
}: {
  message: WaitingMessage
  withdraw?: WithdrawMessage
  onEdit: (message: WaitingMessage) => void
}) {
  const [stage, setStage] = useState<'waiting' | 'asking' | 'taken'>('waiting')
  const takeBack = async (after: () => void) => {
    if (withdraw === undefined) return
    setStage('asking')
    if (await withdraw(message.turnId)) after()
    else setStage('taken')
  }
  return (
    <li className="group/waiting flex min-h-9 items-center gap-2.5 rounded-control px-3 text-text-secondary">
      <Icon
        icon={message.research === undefined ? CornerDownRight : Telescope}
        className="text-text-tertiary"
      />
      <span className="my-1.5 max-h-[8lh] min-w-0 flex-1 overflow-y-auto whitespace-pre-wrap wrap-anywhere">
        {message.research !== undefined && (
          <span className="sr-only">{STRINGS.research.of('')}</span>
        )}
        {message.text}
      </span>
      {stage === 'taken' ? (
        <span role="status" className="text-meta text-text-tertiary">
          {TEXT.alreadyTaken}
        </span>
      ) : (
        withdraw !== undefined && (
          <span className="flex">
            <IconButton
              icon={Pencil}
              size="small"
              label={TEXT.editWaiting}
              disabled={stage === 'asking'}
              onClick={() => void takeBack(() => onEdit(message))}
            />
            <IconButton
              icon={X}
              size="small"
              label={TEXT.removeWaiting}
              disabled={stage === 'asking'}
              onClick={() => void takeBack(() => {})}
            />
          </span>
        )
      )}
    </li>
  )
}

export function WaitingMessages({
  messages,
  withdraw,
  onEdit,
}: {
  messages: readonly WaitingMessage[]
  withdraw?: WithdrawMessage
  onEdit: (message: WaitingMessage) => void
}) {
  if (messages.length === 0) return null
  return (
    <ul aria-label={TEXT.waitingMessages} className="mb-1.5 px-1">
      {messages.map((message) => (
        <WaitingRow key={message.turnId} message={message} withdraw={withdraw} onEdit={onEdit} />
      ))}
    </ul>
  )
}
