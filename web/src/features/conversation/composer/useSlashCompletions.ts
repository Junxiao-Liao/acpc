import { useMemo, useState } from 'react'

import type { SessionCommand } from '../../../hosted/types'
import { matchSlashCommands } from '../slashCommands'
import type { SlashCommandMatch } from '../slashCommands'
import { BUILTIN_COMMANDS } from './composerCompletionUtils'
import type { ComposerBuiltinCommand } from './Composer'

type SlashCompletionParams = {
  draft: string
  setDraft: (value: string) => void
  setDraftAtCursor: (value: string, position: number) => void
  onSend: (text?: string) => Promise<boolean>
  slashCommands?: readonly SessionCommand[]
  harnessSlug?: string
  builtinCommands?: readonly ComposerBuiltinCommand[]
  onBuiltinCommand?: (command: ComposerBuiltinCommand) => void
}

export function useSlashCompletions({
  draft,
  setDraft,
  setDraftAtCursor,
  onSend,
  slashCommands,
  harnessSlug,
  builtinCommands,
  onBuiltinCommand,
}: SlashCompletionParams) {
  const [slashDismissed, setSlashDismissed] = useState<string | undefined>(undefined)
  const builtinSpecs = useMemo(
    () => (builtinCommands ?? []).map((name) => BUILTIN_COMMANDS[name]),
    [builtinCommands],
  )
  const slashMatches = useMemo(() => {
    if (slashDismissed === draft) return []
    return matchSlashCommands(draft, builtinSpecs, slashCommands ?? [], harnessSlug ?? '')
  }, [builtinSpecs, draft, harnessSlug, slashCommands, slashDismissed])

  const fillSlash = (item: SlashCommandMatch) => {
    const value = `${item.displayToken} `
    setSlashDismissed(undefined)
    setDraftAtCursor(value, value.length)
  }

  const activateSlash = (item: SlashCommandMatch) => {
    if (item.source.kind === 'builtin') {
      if (onBuiltinCommand === undefined) {
        fillSlash(item)
        return
      }
      setSlashDismissed(undefined)
      setDraft('')
      onBuiltinCommand(item.name as ComposerBuiltinCommand)
      return
    }
    if (item.inputHint !== undefined) {
      fillSlash(item)
      return
    }
    setSlashDismissed(undefined)
    setDraft(item.dispatchText)
    void onSend(item.dispatchText)
  }

  const builtinSubmission = (): ComposerBuiltinCommand | 'args' | undefined => {
    const trimmed = draft.trimEnd()
    if (!trimmed.startsWith('/') || onBuiltinCommand === undefined) return undefined
    const token = /^\S+/.exec(trimmed)?.[0]
    if (token === undefined) return undefined
    const spec = builtinSpecs.find((candidate) => {
      const names = [candidate.name, ...(candidate.aliases ?? [])]
      return names.some((name) => name.toLowerCase() === token.toLowerCase())
    })
    if (spec === undefined) return undefined
    if (trimmed.slice(token.length).trim() !== '') return 'args'
    return spec.name.replace(/^\/+/, '') as ComposerBuiltinCommand
  }

  return {
    slashMatches,
    activateSlash,
    fillSlash,
    builtinSubmission,
    dismissSlash: () => setSlashDismissed(draft),
    clearSlashDismissal: () => setSlashDismissed(undefined),
  }
}
