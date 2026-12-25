import { Folder, FolderOpen } from 'lucide-react'

import { PillButton } from '../../interface/actions/PillButton'
import { Menu, MenuItem, MenuLabel } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'

export const folderName = (folder: string): string =>
  folder.split(/[\\/]/).filter(Boolean).at(-1) ?? folder

export function FolderMenu({ folder, onOpenOther }: { folder: string; onOpenOther?: () => void }) {
  const name = folderName(folder)
  return (
    <Menu
      side="top"
      trigger={
        <PillButton
          opens
          icon={Folder}
          aria-label={STRINGS.home.folder(name)}
          className="max-w-56 shrink"
        >
          {name}
        </PillButton>
      }
    >
      <MenuLabel>{folder}</MenuLabel>
      {onOpenOther !== undefined && (
        <MenuItem icon={FolderOpen} onSelect={onOpenOther}>
          {STRINGS.home.openOtherFolder}
        </MenuItem>
      )}
    </Menu>
  )
}
