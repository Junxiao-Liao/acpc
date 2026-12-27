import { Ellipsis, KeyRound, Trash2 } from 'lucide-react'

import { HarnessTile } from '../../features/models/HarnessTile'
import { SettingRow } from '../../features/settings/SettingRow'
import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { Menu, MenuItem } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import type { KeyProvider, ModelScope } from './api'

const TEXT = STRINGS.administration.models

function detailOf(provider: KeyProvider, scope: ModelScope): string {
  if (provider.has_key) return scope === 'mine' ? TEXT.ownKey : TEXT.sharedWithAll
  return scope === 'mine' && provider.is_shared ? TEXT.sharedKey : TEXT.noKey
}

export function KeyRow({
  provider,
  scope,
  onEnter,
  onRemove,
}: {
  provider: KeyProvider
  scope: ModelScope
  onEnter: () => void
  onRemove: () => void
}) {
  return (
    <SettingRow
      leading={<HarnessTile name={provider.name} />}
      title={provider.name}
      detail={detailOf(provider, scope)}
    >
      {provider.has_key ? (
        <Menu
          align="end"
          trigger={
            <IconButton
              icon={Ellipsis}
              label={STRINGS.frame.rowActions(provider.name)}
              className="-my-1 -mr-2"
            />
          }
        >
          <MenuItem icon={KeyRound} onSelect={onEnter}>
            {TEXT.replaceKey}
          </MenuItem>
          <MenuItem icon={Trash2} danger onSelect={onRemove}>
            {TEXT.removeKey}
          </MenuItem>
        </Menu>
      ) : (
        <Button
          size="small"
          className="-my-1"
          aria-label={TEXT.addKeyOf(provider.name)}
          onClick={onEnter}
        >
          {TEXT.addKey}
        </Button>
      )}
    </SettingRow>
  )
}
