import type { ReactNode } from 'react'

import type { Conversation, RemoteWorkSummary } from '../types'
import { STRINGS } from '../../strings'

type SidebarWorksSectionProps = {
  works: RemoteWorkSummary[]
  chatButton: (chat: Conversation, badge?: string) => ReactNode
}

export function SidebarWorksSection({ works, chatButton }: SidebarWorksSectionProps) {
  if (works.length === 0) return null
  return (
    <section className="nav-group" aria-label={STRINGS.works.sidebar.liveAgenticWorks}>
      <h3 className="nav-project">{STRINGS.works.sidebar.agenticWorks}</h3>
      <ul className="nav-list">
        {works.map((work) =>
          chatButton(
            {
              kind: 'work',
              id: work.id,
              title: work.title,
              origin: work.origin,
              harness: work.harness,
              cwd: work.cwd,
              controls: work.controls,
              bridge_capabilities: work.bridge_capabilities,
            },
            work.origin === 'local' ? STRINGS.works.sidebar.local : STRINGS.works.sidebar.hosted,
          ),
        )}
      </ul>
    </section>
  )
}
