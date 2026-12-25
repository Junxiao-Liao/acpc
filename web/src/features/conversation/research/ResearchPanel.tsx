import { Tabs } from '../../../interface/layout/Tabs'
import { STRINGS } from '../../../strings'
import { PanelPage } from '../../frame/SidePanel'
import { ActivityList } from './ActivityList'
import type { Research } from './researchTypes'
import { SourcesList } from './SourcesList'
import { sourcesOf } from './sources'

const TEXT = STRINGS.research

export function ResearchPanel({ research, onClose }: { research: Research; onClose: () => void }) {
  const sources = sourcesOf(research)
  return (
    <PanelPage
      title={TEXT.name}
      detail={research.question === '' ? undefined : research.question}
      onClose={onClose}
    >
      <div className="flex h-full flex-col">
        <Tabs
          label={TEXT.name}
          tabs={[
            {
              value: 'activity',
              label: TEXT.activity,
              content: <ActivityList research={research} />,
            },
            {
              value: 'sources',
              label: TEXT.sourcesTab,
              count: sources.length,
              content:
                sources.length === 0 ? (
                  <p className="px-4 py-10 text-center text-text-tertiary">{TEXT.noSources}</p>
                ) : (
                  <div className="p-1.5">
                    <SourcesList sources={sources} />
                  </div>
                ),
            },
          ]}
        />
      </div>
    </PanelPage>
  )
}
