import { Check } from 'lucide-react'
import { HarnessTile } from '../../features/models/HarnessTile'
import { matchesEveryWord } from '../../features/search/matchesEveryWord'
import { Button } from '../../interface/actions/Button'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'
import type { RegistryAgentCandidate } from '../api'

const TEXT = STRINGS.harnesses

export const onThisComputer = (agent: RegistryAgentCandidate) =>
  agent.resolution.kind === 'local_binary'

function AgentRow({
  agent,
  added,
  working,
  onChoose,
}: {
  agent: RegistryAgentCandidate
  added: boolean
  working: boolean
  onChoose: () => void
}) {
  return (
    <li className="flex min-h-14 items-center gap-3 py-2">
      <HarnessTile name={agent.name} />
      <div className="min-w-0 flex-1">
        <p className="truncate font-medium">{agent.name}</p>
        <p className="truncate text-meta text-text-tertiary">{agent.description}</p>
      </div>
      {added ? (
        <span className="flex items-center gap-1.5 px-2.5 text-meta text-text-tertiary">
          <Icon icon={Check} />
          {TEXT.added}
        </span>
      ) : (
        <Button
          size="small"
          working={working}
          aria-label={TEXT.addOne(agent.name)}
          onClick={onChoose}
        >
          {agent.resolution.kind === 'unavailable' ? TEXT.setUp : STRINGS.common.actions.add}
        </Button>
      )}
    </li>
  )
}

export function RegistryAgents({
  agents,
  query,
  addedIds,
  working,
  onChoose,
}: {
  agents: readonly RegistryAgentCandidate[]
  query: string
  addedIds: ReadonlySet<string>
  working: string | null
  onChoose: (agent: RegistryAgentCandidate) => void
}) {
  const shown = agents.filter(({ id, name, description }) =>
    matchesEveryWord(`${name} ${id} ${description}`, query),
  )
  const groups = [
    { label: TEXT.registry.found, agents: shown.filter(onThisComputer) },
    { label: TEXT.registry.more, agents: shown.filter((agent) => !onThisComputer(agent)) },
  ].filter((group) => group.agents.length > 0)
  if (groups.length === 0)
    return <p className="py-6 text-center text-text-tertiary">{TEXT.registry.nothing}</p>
  return groups.map((group) => (
    <section key={group.label} aria-label={group.label} className="pt-4">
      <h3 className="pb-1 text-note font-medium text-text-tertiary">{group.label}</h3>
      <ul className="divide-y divide-border">
        {group.agents.map((agent) => (
          <AgentRow
            key={agent.id}
            agent={agent}
            added={addedIds.has(agent.id)}
            working={working === agent.id}
            onChoose={() => onChoose(agent)}
          />
        ))}
      </ul>
    </section>
  ))
}
