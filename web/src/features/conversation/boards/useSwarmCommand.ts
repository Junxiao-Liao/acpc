import { Users } from 'lucide-react'
import { useMemo } from 'react'

import { STRINGS } from '../../../strings'
import type { ChosenThing } from '../composer/pills/ChosenPill'
import type { AskedInComposer } from '../composer/useResearchCommand'
import { taskOfSwarm } from './swarmCommand'
import type { SwarmChoice } from './useTaskChoices'

export function useSwarmCommand(
  swarm: SwarmChoice | undefined,
  asked: AskedInComposer,
): AskedInComposer & { pills: readonly ChosenThing[] } {
  return useMemo(() => {
    if (swarm === undefined) return { ...asked, pills: [] }
    const { commands } = asked
    const thing = { id: 'swarm', label: STRINGS.boards.name, icon: Users }
    const start = () => swarm.choose(true)
    return {
      commands: {
        ...commands,
        builtin: [...(commands?.builtin ?? []), 'swarm'],
        onBuiltin: (command) => (command === 'swarm' ? start() : commands?.onBuiltin?.(command)),
      },
      added: swarm.chosen ? asked.added : [...asked.added, { ...thing, add: start }],
      pills: swarm.chosen ? [{ ...thing, remove: () => swarm.choose(false) }] : [],
      placeholder: swarm.chosen ? STRINGS.boards.placeholder : asked.placeholder,
      typed: (draft) => {
        const task = taskOfSwarm(draft)
        if (task === null) return asked.typed(draft)
        start()
        return task
      },
    }
  }, [swarm, asked])
}
