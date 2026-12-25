import { type FormEvent, useState } from 'react'

import { STRINGS } from '../../../strings'
import { harnessQualifiedCommand } from '../slashCommands'
import type { ComposerProps } from './composerTypes'
import type { useSlashCompletions } from './useSlashCompletions'

type SubmitOptions = Pick<ComposerProps, 'draft' | 'setDraft' | 'onSend' | 'commands'> & {
  blocked: boolean
  slash: ReturnType<typeof useSlashCompletions>
}

export function useSubmitMessage({
  draft,
  setDraft,
  onSend,
  commands,
  blocked,
  slash,
}: SubmitOptions) {
  const [problem, setProblem] = useState<string | undefined>(undefined)

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (draft.trim() === '') return
    const builtin = slash.builtinSubmission()
    if (builtin === 'args') {
      const token = /^\S+/.exec(draft.trimEnd())?.[0] ?? ''
      setProblem(STRINGS.chat.composer.takesNoArgs(token))
      return
    }
    if (builtin !== undefined) {
      setProblem(undefined)
      setDraft('')
      commands?.onBuiltin?.(builtin)
      return
    }
    if (blocked) return
    const scoped = harnessQualifiedCommand(draft, commands?.harness ?? '')
    if (scoped === undefined || scoped === draft) {
      void onSend()
      return
    }
    setDraft(scoped)
    void onSend(scoped)
  }

  return { submit, problem, clearProblem: () => setProblem(undefined) }
}
