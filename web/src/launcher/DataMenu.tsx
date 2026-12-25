import { ChevronDown, Database, Folder, FolderOpen } from 'lucide-react'

import { folderName } from '../features/navigation/folderNames'
import { Button } from '../interface/actions/Button'
import { Icon } from '../interface/Icon'
import { Menu, MenuItem } from '../interface/overlays/Menu'
import { STRINGS } from '../strings'
import type { LauncherState } from './useLauncher'

const TEXT = STRINGS.launcher

export function DataMenu({ folder, launcher }: { folder: string | null; launcher: LauncherState }) {
  return (
    <Menu
      side="top"
      align="center"
      trigger={
        <Button variant="ghost" size="small" icon={Database} className="max-w-80">
          <span className="truncate">
            {folder === null ? TEXT.sharedData : TEXT.dataIn(folderName(folder))}
          </span>
          <Icon icon={ChevronDown} />
        </Button>
      }
    >
      <MenuItem icon={Database} current={folder === null} onSelect={launcher.shareData}>
        {TEXT.sharedData}
      </MenuItem>
      {folder !== null && (
        <MenuItem icon={Folder} current hint={folder} onSelect={() => {}}>
          {TEXT.dataIn(folderName(folder))}
        </MenuItem>
      )}
      <MenuItem icon={FolderOpen} onSelect={launcher.chooseDataFolder}>
        {TEXT.ownData}
      </MenuItem>
    </Menu>
  )
}
