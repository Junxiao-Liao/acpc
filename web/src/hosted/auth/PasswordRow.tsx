import { useState } from 'react'

import { SettingRow } from '../../features/settings/SettingRow'
import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'
import { ChangePasswordDialog } from './ChangePasswordDialog'

const TEXT = STRINGS.auth

export function PasswordRow() {
  const [changing, setChanging] = useState(false)
  return (
    <SettingRow title={TEXT.password}>
      <Button onClick={() => setChanging(true)}>{TEXT.changePassword}</Button>
      {changing && <ChangePasswordDialog onClose={() => setChanging(false)} />}
    </SettingRow>
  )
}
