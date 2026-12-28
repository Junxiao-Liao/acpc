import { KeyRound, Link, Plus } from 'lucide-react'
import { useState } from 'react'
import { HarnessTile } from '../../features/models/HarnessTile'
import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { Button } from '../../interface/actions/Button'
import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { STRINGS } from '../../strings'
import { AccessRow } from './AccessRow'
import { AddressDialog } from './AddressDialog'
import type { ModelSettings, modelSettingsApi, WebService } from './api'
import { ChooseProviderDialog } from './ChooseProviderDialog'
import { KeyDialog } from './KeyDialog'

const TEXT = STRINGS.administration.models

type Opened = { kind: 'choose' } | { kind: 'enter' | 'remove'; search: WebService }

export function WebSearches({
  searches,
  api,
  working,
  change,
}: {
  searches: readonly WebService[]
  api: ReturnType<typeof modelSettingsApi>
  working: boolean
  change: (save: () => Promise<ModelSettings>, problem: string) => Promise<boolean>
}) {
  const [opened, setOpened] = useState<Opened | null>(null)
  if (searches.length === 0) return null
  const close = () => setOpened(null)
  const isFree = (search: WebService) => !search.needs_key && !search.needs_address
  const inUse = searches
    .filter((search) => search.is_on)
    .toSorted((one, other) => Number(isFree(other)) - Number(isFree(one)))
  return (
    <>
      <SettingGroup
        title={TEXT.webSearch}
        trailing={
          <Button
            size="small"
            icon={Plus}
            aria-label={TEXT.addWebSearch}
            onClick={() => setOpened({ kind: 'choose' })}
          >
            {TEXT.add}
          </Button>
        }
      >
        {inUse.map((search) =>
          isFree(search) ? (
            <SettingRow
              key={search.id}
              leading={<HarnessTile name={search.name} />}
              title={search.name}
              detail={TEXT.free}
            />
          ) : (
            <AccessRow
              key={search.id}
              name={search.name}
              detail={search.address ?? TEXT.paidWithKey}
              added
              icon={search.needs_key ? KeyRound : Link}
              texts={{
                add: TEXT.add,
                addOf: search.name,
                replace: search.needs_key ? TEXT.replaceKey : TEXT.changeAddress,
                remove: TEXT.remove,
              }}
              onEnter={() => setOpened({ kind: 'enter', search })}
              onRemove={() => setOpened({ kind: 'remove', search })}
            />
          ),
        )}
      </SettingGroup>
      {opened?.kind === 'choose' && (
        <ChooseProviderDialog
          title={TEXT.addWebSearch}
          providers={searches.filter((search) => !search.is_on)}
          onClose={close}
          onChoose={(search) => setOpened({ kind: 'enter', search })}
        />
      )}
      {opened?.kind === 'enter' &&
        (opened.search.needs_key ? (
          <KeyDialog
            provider={opened.search}
            working={working}
            onClose={close}
            onSave={(key) =>
              change(() => api.saveWebService(opened.search.id, { key }), TEXT.keyNotSaved)
            }
          />
        ) : (
          <AddressDialog
            name={opened.search.name}
            address={opened.search.address}
            working={working}
            onClose={close}
            onSave={(address) =>
              change(() => api.saveWebService(opened.search.id, { address }), TEXT.notSaved)
            }
          />
        ))}
      {opened?.kind === 'remove' && (
        <ConfirmDialog
          open
          danger
          title={TEXT.removeTitle(opened.search.name)}
          confirm={TEXT.remove}
          onClose={close}
          onConfirm={() => {
            close()
            void change(() => api.removeWebService(opened.search.id), TEXT.notSaved)
          }}
        />
      )}
    </>
  )
}
