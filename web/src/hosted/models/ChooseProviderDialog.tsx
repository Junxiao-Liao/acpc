import { ChevronRight } from 'lucide-react'
import { useState } from 'react'

import { SearchField } from '../../interface/fields/SearchField'
import { Icon } from '../../interface/Icon'
import { ListRow } from '../../interface/layout/ListRow'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { KeyProvider } from './api'

const TEXT = STRINGS.administration.models

export function ChooseProviderDialog({
  providers,
  onChoose,
  onClose,
}: {
  providers: readonly KeyProvider[]
  onChoose: (provider: KeyProvider) => void
  onClose: () => void
}) {
  const [query, setQuery] = useState('')
  const searched = query.trim().toLowerCase()
  const found = providers
    .filter(({ id, name }) => `${name} ${id}`.toLowerCase().includes(searched))
    .toSorted((one, other) => one.name.localeCompare(other.name))
  return (
    <Dialog open onClose={onClose} title={TEXT.chooseProvider}>
      <SearchField label={TEXT.searchProviders} value={query} onChange={setQuery} />
      <div className="-mx-2.5 mt-2 h-[min(24rem,50dvh)] overflow-y-auto">
        {found.map((provider) => (
          <ListRow
            key={provider.id}
            title={provider.name}
            onSelect={() => onChoose(provider)}
            trailing={<Icon icon={ChevronRight} className="text-text-tertiary" />}
          />
        ))}
        {found.length === 0 && (
          <p className="px-2.5 py-6 text-center text-text-tertiary">{TEXT.noProviderFound}</p>
        )}
      </div>
    </Dialog>
  )
}
