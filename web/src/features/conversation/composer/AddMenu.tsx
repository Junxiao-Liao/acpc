import { AtSign, type LucideIcon, Plus, Slash } from 'lucide-react'
import type { RefObject } from 'react'

import { IconButton } from '../../../interface/actions/IconButton'
import { Menu, MenuItem } from '../../../interface/overlays/Menu'
import { STRINGS } from '../../../strings'

const TEXT = STRINGS.chat.composer

export type AddedThing = {
  id: string
  label: string
  icon: LucideIcon
  disabled?: boolean
  add: () => void
}

export function AddMenu({
  areaRef,
  disabled,
  canAddFile,
  canAddCommand,
  others,
  insert,
}: {
  areaRef: RefObject<HTMLTextAreaElement | null>
  disabled: boolean
  canAddFile: boolean
  canAddCommand: boolean
  others: readonly AddedThing[]
  insert: (character: '@' | '/') => void
}) {
  if (!canAddFile && !canAddCommand && others.length === 0) return null
  return (
    <Menu
      side="top"
      focusAfter={areaRef}
      trigger={<IconButton icon={Plus} label={TEXT.add} round disabled={disabled} />}
    >
      {canAddFile && (
        <MenuItem icon={AtSign} detail="@" onSelect={() => insert('@')}>
          {TEXT.addFile}
        </MenuItem>
      )}
      {canAddCommand && (
        <MenuItem icon={Slash} detail="/" onSelect={() => insert('/')}>
          {TEXT.commandsLabel}
        </MenuItem>
      )}
      {others.map(({ id, label, icon, disabled: unusable, add }) => (
        <MenuItem key={id} icon={icon} disabled={unusable} onSelect={add}>
          {label}
        </MenuItem>
      ))}
    </Menu>
  )
}
