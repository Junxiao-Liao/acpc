import { Tabs as BaseTabs } from '@base-ui/react/tabs'
import type { ReactNode } from 'react'

export function Tabs({
  label,
  tabs,
}: {
  label: string
  tabs: ReadonlyArray<{ value: string; label: string; count?: number; content: ReactNode }>
}) {
  return (
    <BaseTabs.Root defaultValue={tabs[0]?.value} className="flex min-h-0 flex-1 flex-col">
      <BaseTabs.List aria-label={label} className="flex gap-5 border-b border-border px-4">
        {tabs.map((tab) => (
          <BaseTabs.Tab
            key={tab.value}
            value={tab.value}
            className="-mx-1.5 -mb-px h-10 px-1.5 outline-offset-[-2px] border-b-2 border-transparent text-interface font-medium text-text-secondary transition-colors hover:text-text data-active:border-text data-active:text-text touch:h-11"
          >
            {tab.label}
            {tab.count !== undefined && tab.count > 0 && (
              <span className="ml-1.5 font-normal text-text-tertiary tabular-nums">
                {tab.count}
              </span>
            )}
          </BaseTabs.Tab>
        ))}
      </BaseTabs.List>
      {tabs.map((tab) => (
        <BaseTabs.Panel
          key={tab.value}
          value={tab.value}
          className="min-h-0 flex-1 overflow-y-auto outline-offset-[-2px]"
        >
          {tab.content}
        </BaseTabs.Panel>
      ))}
    </BaseTabs.Root>
  )
}
