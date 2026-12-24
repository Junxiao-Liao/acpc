import type { Dispatch, SetStateAction } from 'react'
import { useEffect, useId, useState } from 'react'

import type { SessionCommand } from '../../../hosted/types'
import type { ComposerBuiltinCommand, ComposerFileMatch } from './Composer'
import { useFileCompletions } from './useFileCompletions'
import { useSlashCompletions } from './useSlashCompletions'

type ComposerCompletionParams = {
  draft: string
  cursor: number
  setDraft: (value: string) => void
  setDraftAtCursor: (value: string, position: number) => void
  onSend: (text?: string) => Promise<boolean>
  slashCommands?: readonly SessionCommand[]
  harnessSlug?: string
  builtinCommands?: readonly ComposerBuiltinCommand[]
  onBuiltinCommand?: (command: ComposerBuiltinCommand) => void
  searchFiles?: (query: string) => Promise<ComposerFileMatch[]>
}

export function useComposerCompletions(params: ComposerCompletionParams) {
  const listId = useId()
  const slash = useSlashCompletions(params)
  const file = useFileCompletions({
    draft: params.draft,
    cursor: params.cursor,
    slashActive: slash.slashMatches.length > 0,
    searchFiles: params.searchFiles,
    setDraftAtCursor: params.setDraftAtCursor,
  })
  const completionKind: 'slash' | 'file' | undefined =
    slash.slashMatches.length > 0 ? 'slash' : file.fileQueryActive ? 'file' : undefined
  const completionCount =
    completionKind === 'slash'
      ? slash.slashMatches.length
      : completionKind === 'file'
        ? file.visibleFileMatches.length
        : 0
  const completionKey =
    completionKind === undefined
      ? 'none'
      : completionKind === 'slash'
        ? `slash:${params.draft}`
        : `file:${file.atToken?.start ?? 0}:${file.atToken?.query ?? ''}`
  const [selectedState, setSelectedState] = useState({ key: completionKey, index: 0 })
  const rawSelected = selectedState.key === completionKey ? selectedState.index : 0
  const selected = completionCount === 0 ? 0 : Math.min(rawSelected, completionCount - 1)
  const setSelected: Dispatch<SetStateAction<number>> = (next) => {
    setSelectedState((current) => {
      const base = current.key === completionKey ? current.index : 0
      const clamped = completionCount === 0 ? 0 : Math.min(base, completionCount - 1)
      const index = typeof next === 'function' ? next(clamped) : next
      return { key: completionKey, index }
    })
  }

  useEffect(() => {
    if (completionKey === 'none') return
    const element = document.getElementById(`${listId}-${selected}`)
    element?.scrollIntoView({ block: 'nearest' })
  }, [completionKey, listId, selected])

  const activateCompletion = (execute: boolean) => {
    if (completionKind === 'slash') {
      const item = slash.slashMatches[Math.min(selected, slash.slashMatches.length - 1)]
      if (item === undefined) return
      if (execute) slash.activateSlash(item)
      else slash.fillSlash(item)
      return
    }
    if (completionKind === 'file') {
      const item = file.visibleFileMatches[Math.min(selected, file.visibleFileMatches.length - 1)]
      if (item !== undefined) file.acceptFile(item.path)
    }
  }

  const dismissCompletion = () => {
    if (completionKind === 'slash') slash.dismissSlash()
    else if (completionKind === 'file') file.dismissFile()
  }

  return {
    listId,
    selected,
    setSelected,
    completionKind,
    completionCount,
    slash,
    file,
    activateCompletion,
    dismissCompletion,
  }
}
