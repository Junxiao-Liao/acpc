import { LogIn } from 'lucide-react'
import { useState } from 'react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { joinParts, STRINGS } from '../../strings'
import { AccessRow } from './AccessRow'
import type { HarnessSignIn, ModelScope, modelSettingsApi, ServerHarness } from './api'
import { SignInDialog } from './SignInDialog'

const TEXT = STRINGS.administration.models

type Opened = { kind: 'in' | 'out'; harness: ServerHarness; signIn: HarnessSignIn }

function stateOf(signIn: HarnessSignIn, scope: ModelScope): string {
  if (signIn.is_signed_in) return scope === 'mine' ? TEXT.signedIn : TEXT.sharedWithAll
  return scope === 'mine' && signIn.is_shared ? TEXT.sharedKey : TEXT.notSignedIn
}

export function Subscriptions({
  harnesses,
  scope,
  api,
  onSignedIn,
  onSignOut,
}: {
  harnesses: readonly ServerHarness[]
  scope: ModelScope
  api: ReturnType<typeof modelSettingsApi>
  onSignedIn: () => void
  onSignOut: (harness: string, signIn: string) => void
}) {
  const [opened, setOpened] = useState<Opened | null>(null)
  const rows = harnesses
    .filter(({ is_on, version }) => is_on && version !== null)
    .flatMap((harness) => harness.sign_ins.map((signIn) => ({ harness, signIn })))
  if (rows.length === 0) return null
  const close = () => {
    setOpened(null)
    onSignedIn()
  }
  return (
    <>
      <SettingGroup title={TEXT.subscriptions}>
        {rows.map(({ harness, signIn }) => (
          <AccessRow
            key={`${harness.id}/${signIn.id}`}
            name={signIn.name}
            detail={joinParts([stateOf(signIn, scope), harness.name])}
            added={signIn.is_signed_in}
            icon={LogIn}
            texts={{
              add: TEXT.signIn,
              addOf: TEXT.signInTo(signIn.name),
              replace: TEXT.signInAgain,
              remove: TEXT.signOut,
            }}
            onEnter={() => setOpened({ kind: 'in', harness, signIn })}
            onRemove={() => setOpened({ kind: 'out', harness, signIn })}
          />
        ))}
      </SettingGroup>
      {opened?.kind === 'in' && (
        <SignInDialog
          api={api}
          harness={opened.harness.id}
          signIn={opened.signIn}
          shared={scope === 'everybody'}
          onClose={close}
        />
      )}
      {opened?.kind === 'out' && (
        <ConfirmDialog
          open
          danger
          title={TEXT.signOutTitle(opened.signIn.name)}
          text={scope === 'everybody' ? TEXT.signOutSharedText : TEXT.signOutOwnText}
          confirm={TEXT.signOut}
          onClose={() => setOpened(null)}
          onConfirm={() => {
            setOpened(null)
            onSignOut(opened.harness.id, opened.signIn.id)
          }}
        />
      )}
    </>
  )
}
