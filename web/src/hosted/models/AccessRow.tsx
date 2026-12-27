import { Ellipsis, type LucideIcon, Trash2 } from 'lucide-react'

import { HarnessTile } from '../../features/models/HarnessTile'
import { SettingRow } from '../../features/settings/SettingRow'
import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { Menu, MenuItem } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'

export type AccessTexts = { add: string; addOf: string; replace: string; remove: string }

export function AccessRow({
  name,
  detail,
  added,
  icon,
  texts,
  onEnter,
  onRemove,
}: {
  name: string
  detail: string
  added: boolean
  icon: LucideIcon
  texts: AccessTexts
  onEnter: () => void
  onRemove: () => void
}) {
  return (
    <SettingRow leading={<HarnessTile name={name} />} title={name} detail={detail}>
      {added ? (
        <Menu
          align="end"
          trigger={
            <IconButton
              icon={Ellipsis}
              label={STRINGS.frame.rowActions(name)}
              className="-my-1 -mr-2"
            />
          }
        >
          <MenuItem icon={icon} onSelect={onEnter}>
            {texts.replace}
          </MenuItem>
          <MenuItem icon={Trash2} danger onSelect={onRemove}>
            {texts.remove}
          </MenuItem>
        </Menu>
      ) : (
        <Button size="small" className="-my-1" aria-label={texts.addOf} onClick={onEnter}>
          {texts.add}
        </Button>
      )}
    </SettingRow>
  )
}
