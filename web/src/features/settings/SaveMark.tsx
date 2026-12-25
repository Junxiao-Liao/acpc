import { Check } from 'lucide-react'

import { Spinner } from '../../interface/feedback/Spinner'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'

export type SaveState = 'untouched' | 'saving' | 'saved'

export function SaveMark({ state }: { state: SaveState }) {
  return (
    <span
      role="status"
      className="flex h-8 items-center gap-1.5 text-meta text-text-tertiary [&_svg]:size-3.5"
    >
      {state === 'saving' && (
        <>
          <Spinner />
          {STRINGS.settings.saving}
        </>
      )}
      {state === 'saved' && (
        <>
          <Icon icon={Check} className="text-success" />
          {STRINGS.settings.saved}
        </>
      )}
    </span>
  )
}
