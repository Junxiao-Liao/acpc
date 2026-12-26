import { Bot, Plus } from 'lucide-react'
import { useState } from 'react'

import { harnessName } from '../../features/models/agentNames'
import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingsActions } from '../../features/settings/SettingsActions'
import { Button } from '../../interface/actions/Button'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'
import { AddHarnessDialog } from './AddHarnessDialog'
import { HarnessForm } from './HarnessForm'
import { HarnessLoginDialog } from './HarnessLoginDialog'
import { HarnessRow } from './HarnessRow'
import { checkHarness, useHarnessStates } from './harnessChecks'
import { draftOfHarness } from './harnessDraft'
import { useHarnessChanges } from './useHarnessChanges'
import { useLocalLogin } from './useLocalLogin'

const TEXT = STRINGS.harnesses

type Open = { kind: 'add' } | { kind: 'edit' | 'remove'; harness: Harness }

export function HarnessesSetting({ workspace }: { workspace: LocalWorkspaceState }) {
  const { api, refresh, report } = workspace
  const harnesses = workspace.harnesses ?? []
  const [open, setOpen] = useState<Open | null>(null)
  const stateOf = useHarnessStates(api, harnesses, refresh)
  const changes = useHarnessChanges(api, refresh, report)
  const check = (harness: Harness | undefined) => {
    if (api !== undefined && harness !== undefined) void checkHarness(api, harness, refresh)
  }
  const login = useLocalLogin(api, report, (id) => check(harnesses.find((item) => item.id === id)))
  const close = () => setOpen(null)
  const addButton = (
    <Button variant="primary" size="small" icon={Plus} onClick={() => setOpen({ kind: 'add' })}>
      {TEXT.add}
    </Button>
  )
  return (
    <>
      {harnesses.length > 0 ? (
        <>
          <SettingsActions>{addButton}</SettingsActions>
          <SettingGroup>
            <ul className="divide-y divide-border">
              {harnesses.map((harness) => (
                <HarnessRow
                  key={harness.id}
                  harness={harness}
                  state={stateOf(harness)}
                  working={login.starting || changes.working === harness.id}
                  actions={{
                    signIn: () => void login.start(harness.id),
                    check: () => check(harness),
                    edit: () => setOpen({ kind: 'edit', harness }),
                    remove: () => setOpen({ kind: 'remove', harness }),
                  }}
                />
              ))}
            </ul>
          </SettingGroup>
        </>
      ) : (
        <EmptyState icon={Bot} title={TEXT.empty} text={TEXT.emptyText} action={addButton} />
      )}
      {login.attempt !== null && (
        <HarnessLoginDialog
          harness={login.attempt.harness}
          status={login.attempt.status}
          onClose={login.close}
        />
      )}
      {open?.kind === 'add' && (
        <AddHarnessDialog api={api} harnesses={harnesses} changes={changes} onClose={close} />
      )}
      {open?.kind === 'edit' && (
        <Dialog
          open
          onClose={close}
          width="medium"
          title={TEXT.form.editTitle(harnessName(open.harness.id))}
        >
          <HarnessForm
            api={api}
            first={draftOfHarness(open.harness)}
            earlierId={open.harness.id}
            moreShown={stateOf(open.harness).state === 'signIn'}
            confirm={STRINGS.common.actions.save}
            save={changes.save}
            onSaved={close}
            onCancel={close}
          />
        </Dialog>
      )}
      {open?.kind === 'remove' && (
        <ConfirmDialog
          open
          danger
          title={TEXT.removeTitle(harnessName(open.harness.id))}
          text={TEXT.removeText}
          confirm={STRINGS.common.actions.remove}
          working={changes.working !== null}
          onClose={close}
          onConfirm={() => void changes.remove(open.harness.id).then(close)}
        />
      )}
    </>
  )
}
