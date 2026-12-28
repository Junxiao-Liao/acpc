import { Plus } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { Button } from '../../interface/actions/Button'
import { LoadProblem } from '../../interface/feedback/LoadProblem'
import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { STRINGS } from '../../strings'
import { useServerValue } from '../administration/useServerValue'
import { type KeyProvider, type ModelScope, modelSettingsApi, type ServerHarness } from './api'
import { ChooseModelsDialog } from './ChooseModelsDialog'
import { ChooseProviderDialog } from './ChooseProviderDialog'
import { KeyDialog } from './KeyDialog'
import { KeyRow } from './KeyRow'
import { ServerHarnessRow, type SharedAccess } from './ServerHarnessRow'
import { Subscriptions } from './Subscriptions'

const TEXT = STRINGS.administration.models
const TIME_BETWEEN_LOOKS_MS = 1500

type Opened =
  | { kind: 'choose' }
  | { kind: 'key' | 'remove'; provider: KeyProvider }
  | { kind: 'models'; harness: ServerHarness }

function sharedAccess(harness: ServerHarness, providers: readonly KeyProvider[]): SharedAccess {
  if (harness.sign_ins.some((signIn) => signIn.is_shared)) return 'subscription'
  const hasKey = providers.some(({ id, is_shared }) => is_shared && harness.providers.includes(id))
  return hasKey ? 'key' : null
}

export function ModelsSettings({ scope }: { scope: ModelScope }) {
  const api = useMemo(() => modelSettingsApi(scope), [scope])
  const settings = useServerValue(api.read)
  const [opened, setOpened] = useState<Opened | null>(null)
  const { value, load } = settings
  const atWork = value?.harnesses.some((harness) => harness.work !== null) === true
  useEffect(() => {
    if (!atWork) return
    const looking = window.setInterval(load, TIME_BETWEEN_LOOKS_MS)
    return () => window.clearInterval(looking)
  }, [atWork, load])
  if (value === null)
    return settings.failed ? <LoadProblem text={TEXT.notLoaded} retry={load} /> : null

  const managed = scope === 'everybody'
  const harnesses = value.harnesses.filter((harness) => managed || harness.is_on)
  const usable = value.providers.filter(({ has_key, is_shared }) => has_key || is_shared)
  const close = () => setOpened(null)
  return (
    <>
      <SettingGroup
        title={TEXT.keys}
        trailing={
          <Button size="small" icon={Plus} onClick={() => setOpened({ kind: 'choose' })}>
            {TEXT.addKey}
          </Button>
        }
      >
        {usable.length === 0 && <SettingRow title={TEXT.noKeyYet} />}
        {usable.map((provider) => (
          <KeyRow
            key={provider.id}
            provider={provider}
            scope={scope}
            onEnter={() => setOpened({ kind: 'key', provider })}
            onRemove={() => setOpened({ kind: 'remove', provider })}
          />
        ))}
      </SettingGroup>
      <Subscriptions
        harnesses={value.harnesses}
        scope={scope}
        api={api}
        onSignedIn={load}
        onSignOut={(harness, signIn) =>
          void settings.change(() => api.signOut(harness, signIn), TEXT.notSaved)
        }
      />
      <SettingGroup title={TEXT.harnesses}>
        {harnesses.map((harness) => (
          <ServerHarnessRow
            key={harness.id}
            harness={harness}
            shared={managed ? null : sharedAccess(harness, value.providers)}
            actions={
              managed
                ? {
                    turn: (on) =>
                      void settings.change(() => api.turn(harness.id, on), TEXT.notSaved),
                    update: () => void settings.change(() => api.update(harness.id), TEXT.notSaved),
                  }
                : undefined
            }
            onChoose={() => setOpened({ kind: 'models', harness })}
          />
        ))}
      </SettingGroup>
      {opened?.kind === 'choose' && (
        <ChooseProviderDialog
          providers={value.providers.filter(({ has_key }) => !has_key)}
          onClose={close}
          onChoose={(provider) => setOpened({ kind: 'key', provider })}
        />
      )}
      {opened?.kind === 'key' && (
        <KeyDialog
          provider={opened.provider}
          working={settings.working}
          onClose={close}
          onSave={(key) =>
            settings.change(() => api.saveKey(opened.provider.id, key), TEXT.keyNotSaved)
          }
        />
      )}
      {opened?.kind === 'remove' && (
        <ConfirmDialog
          open
          danger
          title={TEXT.removeKeyTitle(opened.provider.name)}
          text={managed ? TEXT.removeSharedKeyText : TEXT.removeOwnKeyText}
          confirm={TEXT.removeKey}
          onClose={close}
          onConfirm={() => {
            close()
            void settings.change(() => api.removeKey(opened.provider.id), TEXT.notSaved)
          }}
        />
      )}
      {opened?.kind === 'models' && (
        <ChooseModelsDialog
          harness={opened.harness}
          working={settings.working}
          onClose={close}
          onSave={(rules) =>
            settings.change(() => api.saveRules(opened.harness.id, rules), TEXT.notSaved)
          }
        />
      )}
    </>
  )
}
