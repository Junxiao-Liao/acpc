import { Telescope } from 'lucide-react'
import { useMemo } from 'react'

import { STRINGS } from '../../../strings'
import type { ResearchChoice } from '../research/useResearchChoice'
import type { AddedThing } from './AddMenu'
import type { ComposerCommands } from './composerTypes'

const TYPED_COMMAND = /^\/deep-research\s+/i
const TYPED_DEPTH = /^--deep\s+/i

export type AskedInComposer = {
  commands: ComposerCommands | undefined
  added: readonly AddedThing[]
  placeholder: string | undefined
  typed: (draft: string) => string
}

export function useResearchCommand(
  research: ResearchChoice | undefined,
  commands: ComposerCommands | undefined,
): AskedInComposer {
  return useMemo(() => {
    if (research === undefined)
      return { commands, added: [], placeholder: undefined, typed: (draft) => draft }
    const start = () => research.choose(research.depth ?? 'standard')
    return {
      commands: {
        ...commands,
        builtin: [...(commands?.builtin ?? []), 'deep-research'],
        onBuiltin: (command) =>
          command === 'deep-research' ? start() : commands?.onBuiltin?.(command),
      },
      added:
        research.depth === null
          ? [{ id: 'research', label: STRINGS.research.name, icon: Telescope, add: start }]
          : [],
      placeholder: research.depth === null ? undefined : STRINGS.research.placeholder,
      typed: (draft) => {
        const command = TYPED_COMMAND.exec(draft)
        if (command === null && research.depth === null) return draft
        const question = draft.slice(command?.[0].length ?? 0)
        const deep = TYPED_DEPTH.exec(question)
        if (deep !== null) research.choose('deep')
        else if (command !== null) start()
        return question.slice(deep?.[0].length ?? 0)
      },
    }
  }, [research, commands])
}
