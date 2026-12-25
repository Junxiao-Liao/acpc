import { useCallback, useEffect, useState } from 'react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { Button } from '../../interface/actions/Button'
import { Dialog } from '../../interface/overlays/Dialog'
import { joinParts, STRINGS } from '../../strings'
import type { RemoteAccount } from '../api'
import { RemoteSignInForm } from './RemoteSignInForm'
import { hostOf, readAccount } from './remoteAccount'

const TEXT = STRINGS.remoteControl

export function RemoteControlSetting() {
  const [account, setAccount] = useState<RemoteAccount | null>(null)
  const [signingIn, setSigningIn] = useState(false)
  const read = useCallback(async () => setAccount(await readAccount()), [])
  useEffect(() => void read(), [read])
  if (account === null) return null
  const known = account.address !== ''
  return (
    <>
      <SettingGroup>
        <SettingRow
          title={known ? hostOf(account.address) : TEXT.noServer}
          detail={
            known
              ? joinParts([account.email, !account.hasToken && TEXT.signedOut])
              : TEXT.settingPurpose
          }
        >
          <div className="flex gap-2">
            {known && (
              <Button
                variant="ghost"
                onClick={() => void window.acpcLocal?.signOutRemote().then(read)}
              >
                {account.hasToken ? TEXT.signOut : STRINGS.common.actions.remove}
              </Button>
            )}
            {!account.hasToken && <Button onClick={() => setSigningIn(true)}>{TEXT.signIn}</Button>}
          </div>
        </SettingRow>
      </SettingGroup>
      {signingIn && (
        <Dialog open onClose={() => setSigningIn(false)} title={TEXT.signIn}>
          <RemoteSignInForm
            account={account}
            onSignedIn={async () => {
              await read()
              setSigningIn(false)
              return null
            }}
          />
        </Dialog>
      )}
    </>
  )
}
