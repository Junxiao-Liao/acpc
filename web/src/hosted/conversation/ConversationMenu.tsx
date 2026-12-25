import { ArrowLeftRight, Info, Trash2, Unplug, X } from 'lucide-react'
import { useState } from 'react'

import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { MenuItem, MenuSeparator } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import type { Conversation as Selection } from '../types'

type LeaveChoice = {
  label: string
  title: (conversation: string) => string
  text: string
  icon: typeof X
}

type Left = Pick<Selection, 'kind' | 'origin' | 'title'>

export function leaveChoice(selection: Pick<Selection, 'kind' | 'origin'>): LeaveChoice {
  const words = STRINGS.chat.conversation
  if (selection.kind === 'cloud')
    return {
      label: words.deleteChat,
      title: words.deleteChatTitle,
      text: words.deleteChatText,
      icon: Trash2,
    }
  if (selection.kind === 'secret')
    return {
      label: words.closeTemporary,
      title: words.closeTemporaryTitle,
      text: words.closeTemporaryText,
      icon: X,
    }
  return selection.origin === 'local'
    ? { label: words.detach, title: words.detachTitle, text: words.detachText, icon: Unplug }
    : {
        label: words.endSession,
        title: words.endSessionTitle,
        text: words.endSessionText,
        icon: X,
      }
}

export function ConversationMenu({
  selection,
  canSwitchHarness,
  onDetails,
  onSwitchHarness,
  onLeave,
}: {
  selection: Selection
  canSwitchHarness: boolean
  onDetails: () => void
  onSwitchHarness: () => void
  onLeave: () => void
}) {
  const leave = leaveChoice(selection)
  return (
    <>
      <MenuItem icon={Info} onSelect={onDetails}>
        {STRINGS.chat.details.title}
      </MenuItem>
      {canSwitchHarness && (
        <MenuItem icon={ArrowLeftRight} onSelect={onSwitchHarness}>
          {STRINGS.works.localConversation.switchHarness}
        </MenuItem>
      )}
      <MenuSeparator />
      <MenuItem icon={leave.icon} danger={selection.kind !== 'work'} onSelect={onLeave}>
        {leave.label}
      </MenuItem>
    </>
  )
}

export function LeaveDialog({
  selection,
  onConfirm,
  onClose,
}: {
  selection: Left
  onConfirm: () => Promise<unknown>
  onClose: () => void
}) {
  const [working, setWorking] = useState(false)
  const leave = leaveChoice(selection)
  return (
    <ConfirmDialog
      open
      title={leave.title(selection.title)}
      text={leave.text}
      confirm={leave.label}
      danger={selection.kind !== 'work' || selection.origin !== 'local'}
      working={working}
      onClose={onClose}
      onConfirm={() => {
        setWorking(true)
        void onConfirm().finally(onClose)
      }}
    />
  )
}
