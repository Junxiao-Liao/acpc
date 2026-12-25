import { type FormEvent, useState } from 'react'

import type { HarnessInput, LocalApi } from '../api'
import type { DraftProblem } from './HarnessFields'
import { probe } from './harnessChecks'
import { type HarnessDraft, harnessOfDraft } from './harnessDraft'
import type { HarnessChanges } from './useHarnessChanges'

async function started(api: LocalApi, input: HarnessInput) {
  const reply = await probe(api, input)
  if (!reply.ok) return { ok: false as const, error: reply.error }
  const known = input.args.length > 0 || reply.resolved_args === undefined
  return {
    ok: true as const,
    input: known
      ? input
      : {
          ...input,
          command: reply.resolved_command ?? input.command,
          args: reply.resolved_args ?? [],
        },
  }
}

export function useHarnessForm({
  api,
  first,
  earlierId,
  save,
  onSaved,
}: {
  api: LocalApi | undefined
  first: HarnessDraft
  earlierId?: string
  save: HarnessChanges['save']
  onSaved: () => void
}) {
  const [draft, setDraft] = useState(first)
  const [working, setWorking] = useState(false)
  const [problem, setProblem] = useState<DraftProblem | null>(null)
  const [noAnswer, setNoAnswer] = useState<string | null>(null)

  const change = (next: Partial<HarnessDraft>) => {
    setDraft((current) => ({ ...current, ...next }))
    setProblem(null)
    setNoAnswer(null)
  }

  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || working) return
    const built = harnessOfDraft(draft)
    if (!built.ok) {
      setProblem({ field: built.field, text: built.problem })
      return
    }
    setWorking(true)
    const answer =
      noAnswer === null
        ? await started(api, built.input)
        : { ok: true as const, input: built.input }
    if (!answer.ok) setNoAnswer(answer.error)
    else if (await save(built.id, answer.input, earlierId)) onSaved()
    setWorking(false)
  }

  return { draft, change, working, problem, noAnswer, submit }
}
