import { Bot } from 'lucide-react'

import { routeAddress } from '../../features/navigation/routes'
import { LinkButton } from '../../interface/actions/LinkButton'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { STRINGS } from '../../strings'

export function NeedsHarness() {
  return (
    <EmptyState
      icon={Bot}
      title={STRINGS.harnesses.empty}
      action={
        <LinkButton
          variant="primary"
          href={routeAddress({ page: 'settings', section: 'harnesses' })}
        >
          {STRINGS.harnesses.add}
        </LinkButton>
      }
    />
  )
}
