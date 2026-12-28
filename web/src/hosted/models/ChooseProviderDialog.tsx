import { ChevronRight } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { SearchField } from '../../interface/fields/SearchField'
import { Icon } from '../../interface/Icon'
import { ListRow } from '../../interface/layout/ListRow'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'

const TEXT = STRINGS.administration.models

export function ChooseProviderDialog<Provider extends { id: string; name: string }>({
  title = TEXT.chooseProvider,
  providers,
  footer,
  onChoose,
  onClose,
}: {
  title?: string
  providers: readonly Provider[]
  footer?: ReactNode
  onChoose: (provider: Provider) => void
  onClose: () => void
}) {
  const [query, setQuery] = useState('')
  const searched = query.trim().toLowerCase()
  const found = providers
    .filter(({ id, name }) => `${name} ${id}`.toLowerCase().includes(searched))
    .toSorted((one, other) => one.name.localeCompare(other.name))
  return (
    <Dialog open onClose={onClose} title={title} footer={footer}>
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
