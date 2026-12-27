import { KeyRound } from 'lucide-react'

import { STRINGS } from '../../strings'
import { AccessRow } from './AccessRow'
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
    <AccessRow
      name={provider.name}
      detail={detailOf(provider, scope)}
      added={provider.has_key}
      icon={KeyRound}
      texts={{
        add: TEXT.addKey,
        addOf: TEXT.addKeyOf(provider.name),
        replace: TEXT.replaceKey,
        remove: TEXT.removeKey,
      }}
      onEnter={onEnter}
      onRemove={onRemove}
    />
  )
}
