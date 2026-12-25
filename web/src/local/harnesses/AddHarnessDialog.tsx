import { ExternalLink, Terminal } from 'lucide-react'
import { useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { ErrorNotice } from '../../interface/feedback/ErrorNotice'
import { Skeleton } from '../../interface/feedback/Skeleton'
import { Spinner } from '../../interface/feedback/Spinner'
import { SearchField } from '../../interface/fields/SearchField'
import { Icon } from '../../interface/Icon'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { Harness, LocalApi, RegistryAgentCandidate } from '../api'
import { HarnessForm } from './HarnessForm'
import { EMPTY_DRAFT, formatCommandLine, type HarnessDraft } from './harnessDraft'
import { PackageConsent, type PackageRunner } from './PackageConsent'
import { RegistryAgents } from './RegistryAgents'
import type { HarnessChanges } from './useHarnessChanges'
import { useRegistry } from './useRegistry'

const TEXT = STRINGS.harnesses

type View =
  | { kind: 'list' }
  | { kind: 'package'; agent: RegistryAgentCandidate; runner: PackageRunner }
  | { kind: 'command'; draft: HarnessDraft; guide?: string }

function commandView(agent: RegistryAgentCandidate): View {
  const { resolution } = agent
  const known = resolution.kind === 'unavailable'
  return {
    kind: 'command',
    guide: agent.website ?? agent.repository ?? undefined,
    draft: {
      ...EMPTY_DRAFT,
      name: agent.id,
      commandLine: known
        ? formatCommandLine(resolution.expected_binary ?? '', resolution.suggested_args)
        : '',
    },
  }
}

function GuideLink({ address }: { address: string }) {
  return (
    <a
      href={address}
      target="_blank"
      rel="noopener noreferrer"
      className="inline-flex items-center gap-1.5 self-start font-medium text-accent underline-offset-2 hover:underline"
    >
      {TEXT.registry.guide}
      <Icon icon={ExternalLink} />
    </a>
  )
}

function AgentList({
  api,
  addedIds,
  working,
  onChoose,
  onOwnCommand,
}: {
  api: LocalApi | undefined
  addedIds: ReadonlySet<string>
  working: string | null
  onChoose: (agent: RegistryAgentCandidate) => void
  onOwnCommand: () => void
}) {
  const [query, setQuery] = useState('')
  const registry = useRegistry(api)
  return (
    <div className="flex h-[min(32rem,70dvh)] flex-col">
      <SearchField
        label={TEXT.registry.search}
        value={query}
        onChange={setQuery}
        trailing={registry.agents !== null && registry.working && <Spinner />}
      />
      <div className="-mx-5 min-h-0 flex-1 overflow-y-auto px-5 pb-3">
        {registry.problem !== null && (
          <div className="pt-4">
            <ErrorNotice
              title={registry.problem}
              actions={
                <Button size="small" onClick={registry.load}>
                  {STRINGS.common.actions.retry}
                </Button>
              }
            />
          </div>
        )}
        {registry.agents === null && registry.problem === null && (
          <div role="status" className="flex flex-col gap-3 pt-5">
            <span className="sr-only">{STRINGS.frame.loading}</span>
            {[1, 2, 3, 4, 5].map((key) => (
              <Skeleton key={key} className="h-11" />
            ))}
          </div>
        )}
        {registry.agents !== null && (
          <RegistryAgents
            agents={registry.agents}
            query={query}
            addedIds={addedIds}
            working={working}
            onChoose={onChoose}
          />
        )}
      </div>
      <div className="-mx-5 border-t border-border px-3 pt-2">
        <Button variant="ghost" icon={Terminal} onClick={onOwnCommand}>
          {TEXT.registry.ownCommand}
        </Button>
      </div>
    </div>
  )
}

const TITLES: Record<View['kind'], (view: View) => string> = {
  list: () => TEXT.add,
  package: (view) => (view.kind === 'package' ? TEXT.addOne(view.agent.name) : TEXT.add),
  command: () => TEXT.add,
}

export function AddHarnessDialog({
  api,
  harnesses,
  changes,
  onClose,
}: {
  api: LocalApi | undefined
  harnesses: readonly Harness[]
  changes: HarnessChanges
  onClose: () => void
}) {
  const [view, setView] = useState<View>({ kind: 'list' })
  const back = () => setView({ kind: 'list' })
  const add = async (agent: RegistryAgentCandidate, command: string, args: string[]) => {
    if (await changes.add(agent.id, command, args)) onClose()
  }
  const choose = (agent: RegistryAgentCandidate) => {
    const { resolution } = agent
    if (resolution.kind === 'local_binary') void add(agent, resolution.command, resolution.args)
    else if (resolution.kind === 'package_runner')
      setView({ kind: 'package', agent, runner: resolution })
    else setView(commandView(agent))
  }
  return (
    <Dialog open onClose={onClose} width="medium" title={TITLES[view.kind](view)}>
      {view.kind === 'list' && (
        <AgentList
          api={api}
          addedIds={new Set(harnesses.map(({ id }) => id))}
          working={changes.working}
          onChoose={choose}
          onOwnCommand={() => setView({ kind: 'command', draft: EMPTY_DRAFT })}
        />
      )}
      {view.kind === 'package' && (
        <PackageConsent
          runner={view.runner}
          working={changes.working !== null}
          onBack={back}
          onAdd={() => void add(view.agent, view.runner.command, view.runner.args)}
        />
      )}
      {view.kind === 'command' && (
        <HarnessForm
          api={api}
          first={view.draft}
          confirm={STRINGS.common.actions.add}
          intro={view.guide === undefined ? undefined : <GuideLink address={view.guide} />}
          save={changes.save}
          onSaved={onClose}
          onCancel={back}
        />
      )}
    </Dialog>
  )
}
