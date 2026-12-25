import { useMemo, useState } from 'react'

import { Page } from '../../features/frame/Page'
import { Greeting } from '../../features/home/Greeting'
import { Button } from '../../interface/actions/Button'
import { Skeleton } from '../../interface/feedback/Skeleton'
import { STRINGS } from '../../strings'
import { AddHarnessDialog } from '../harnesses/AddHarnessDialog'
import { HarnessTile } from '../harnesses/HarnessTile'
import { onThisComputer } from '../harnesses/RegistryAgents'
import { useHarnessChanges } from '../harnesses/useHarnessChanges'
import { useRegistry } from '../harnesses/useRegistry'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'

const TEXT = STRINGS.harnesses

export function FirstHarness({ workspace }: { workspace: LocalWorkspaceState }) {
  const { api, refresh, report } = workspace
  const registry = useRegistry(api)
  const changes = useHarnessChanges(api, refresh, report)
  const [adding, setAdding] = useState(false)
  const found = useMemo(() => registry.agents?.filter(onThisComputer), [registry.agents])
  const searching = found === undefined && registry.problem === null
  return (
    <Page title="">
      <div className="mx-auto flex min-h-[calc(100dvh-12rem)] max-w-md flex-col justify-center gap-6">
        <div className="text-center">
          <Greeting title={TEXT.start.title} />
        </div>
        {searching && (
          <div role="status">
            <span className="sr-only">{STRINGS.frame.loading}</span>
            <Skeleton className="h-34 rounded-card" />
          </div>
        )}
        {found !== undefined && found.length > 0 && (
          <ul
            aria-label={TEXT.registry.found}
            className="divide-y divide-border rounded-card border border-border bg-surface"
          >
            {found.map(({ id, name, resolution }) => (
              <li key={id} className="flex min-h-16 items-center gap-3 px-4">
                <HarnessTile name={name} />
                <span className="min-w-0 flex-1 truncate font-medium">{name}</span>
                <Button
                  variant="primary"
                  size="small"
                  aria-label={`${TEXT.start.use} ${name}`}
                  working={changes.working === id}
                  onClick={() => {
                    if (resolution.kind === 'local_binary')
                      void changes.add(id, resolution.command, resolution.args)
                  }}
                >
                  {TEXT.start.use}
                </Button>
              </li>
            ))}
          </ul>
        )}
        {!searching && (found?.length ?? 0) === 0 && (
          <p className="text-center text-text-secondary">{TEXT.start.nothingFound}</p>
        )}
        <Button
          variant={(found?.length ?? 0) > 0 || searching ? 'ghost' : 'primary'}
          className="self-center"
          onClick={() => setAdding(true)}
        >
          {TEXT.start.others}
        </Button>
      </div>
      {adding && (
        <AddHarnessDialog
          api={api}
          harnesses={workspace.harnesses ?? []}
          changes={changes}
          onClose={() => setAdding(false)}
        />
      )}
    </Page>
  )
}
