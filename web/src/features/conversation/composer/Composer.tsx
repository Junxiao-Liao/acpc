import type { FormEvent, ReactNode } from 'react'
import { useEffect, useState } from 'react'

import type { SessionCommand } from '../../../hosted/types'
import { classNames } from '../../../interface/classNames'
import { STRINGS } from '../../../strings'
import { harnessQualifiedCommand } from '../slashCommands'
import type { StopTurn } from '../useStopTurn'
import { coarsePointer } from './composerCompletionUtils'
import { FileMentionPopup } from './FileMentionPopup'
import { SendButton } from './SendButton'
import { SlashMenuPopup } from './SlashMenuPopup'
import { useComposerCompletions } from './useComposerCompletions'
import { useComposerCursor } from './useComposerCursor'
import { useComposerKeyDown } from './useComposerKeyDown'

export type ComposerFileMatch = {
  path: string
  deprioritized?: boolean
}

export type ComposerBuiltinCommand = 'connect' | 'tiers' | 'bridge'

type ComposerProps = {
  draft: string
  setDraft: (value: string) => void
  onSend: (text?: string) => Promise<boolean>
  disabled: boolean
  sending: boolean
  placeholder?: string
  label?: string
  tools?: ReactNode
  control?: ReactNode
  note?: ReactNode
  tone?: 'usual' | 'temporary'
  focusOnOpen?: boolean
  turn?: StopTurn
  slashCommands?: readonly SessionCommand[]
  harnessSlug?: string
  builtinCommands?: readonly ComposerBuiltinCommand[]
  onBuiltinCommand?: (command: ComposerBuiltinCommand) => void
  searchFiles?: (query: string) => Promise<ComposerFileMatch[]>
}

export function Composer({
  draft,
  setDraft,
  onSend,
  disabled,
  sending,
  placeholder = STRINGS.chat.composer.placeholder,
  label = STRINGS.chat.composer.message,
  tools,
  control,
  note,
  tone = 'usual',
  focusOnOpen = false,
  turn,
  slashCommands,
  harnessSlug,
  builtinCommands,
  onBuiltinCommand,
  searchFiles,
}: ComposerProps) {
  const [commandNotice, setCommandNotice] = useState('')
  const [composing, setComposing] = useState(false)
  const { areaRef, cursor, setDraftAtCursor, updateCursor } = useComposerCursor(draft, setDraft)
  const {
    listId,
    selected,
    setSelected,
    completionKind,
    completionCount,
    slash,
    file,
    activateCompletion,
    dismissCompletion,
  } = useComposerCompletions({
    draft,
    cursor,
    setDraft,
    setDraftAtCursor,
    onSend,
    slashCommands,
    harnessSlug,
    builtinCommands,
    onBuiltinCommand,
    searchFiles,
  })

  useEffect(() => {
    if (focusOnOpen && !coarsePointer()) areaRef.current?.focus()
  }, [focusOnOpen, areaRef])

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (disabled || sending || draft.trim() === '') return
    const builtin = slash.builtinSubmission()
    if (builtin === 'args') {
      const token = /^\S+/.exec(draft.trimEnd())?.[0] ?? ''
      setCommandNotice(STRINGS.chat.composer.takesNoArgs(token))
      return
    }
    if (builtin !== undefined) {
      setCommandNotice('')
      setDraft('')
      onBuiltinCommand?.(builtin)
      return
    }
    const scoped = harnessQualifiedCommand(draft, harnessSlug ?? '')
    if (scoped !== undefined && scoped !== draft) {
      setDraft(scoped)
      void onSend(scoped)
      return
    }
    void onSend()
  }

  const keyDown = useComposerKeyDown({
    completionKind,
    completionCount,
    composing,
    setSelected,
    activateCompletion,
    dismissCompletion,
  })

  const completing =
    completionKind === undefined
      ? {}
      : {
          role: 'combobox',
          'aria-autocomplete': 'list' as const,
          'aria-controls': listId,
          'aria-expanded': true,
          'aria-activedescendant':
            completionCount === 0
              ? undefined
              : `${listId}-${Math.min(selected, completionCount - 1)}`,
        }

  return (
    <form onSubmit={submit} className="w-full">
      <label className="sr-only" htmlFor="composer-message">
        {label}
      </label>
      <div
        className={classNames(
          'relative rounded-composer border bg-surface shadow-composer transition-colors',
          tone === 'temporary'
            ? 'border-dashed border-text-tertiary focus-within:border-text'
            : 'border-border-strong focus-within:border-text-tertiary',
        )}
      >
        {completionKind === 'slash' && (
          <SlashMenuPopup
            listId={listId}
            draft={draft}
            matches={slash.slashMatches}
            selected={selected}
            setSelected={setSelected}
            activateSlash={slash.activateSlash}
          />
        )}
        {completionKind === 'file' && (
          <FileMentionPopup
            listId={listId}
            matches={file.visibleFileMatches}
            loading={file.filesLoading}
            selected={selected}
            setSelected={setSelected}
            acceptFile={file.acceptFile}
          />
        )}
        <textarea
          ref={areaRef}
          id="composer-message"
          rows={1}
          maxLength={3000}
          value={draft}
          placeholder={placeholder}
          className="block max-h-[40dvh] min-h-7 w-full resize-none overflow-y-auto bg-transparent px-4.5 pt-3.5 pb-1 text-conversation leading-6 outline-none touch:text-[1rem]"
          {...completing}
          onChange={(event) => {
            updateCursor(event.currentTarget)
            setCommandNotice('')
            setDraft(event.target.value)
          }}
          onSelect={(event) => updateCursor(event.currentTarget)}
          onClick={(event) => updateCursor(event.currentTarget)}
          onKeyDown={keyDown}
          onCompositionStart={() => setComposing(true)}
          onCompositionEnd={() => setComposing(false)}
          disabled={disabled}
        />
        <div className="flex items-center gap-1 px-2.5 pt-1 pb-2.5">
          {tools}
          <div className="min-w-0 flex-1" />
          {control}
          <SendButton
            empty={draft.trim() === ''}
            disabled={disabled}
            sending={sending}
            turn={turn}
          />
        </div>
      </div>
      {(commandNotice !== '' || note !== undefined) && (
        <div role="status" className="px-4 pt-2 text-center text-note text-text-tertiary">
          {commandNotice === '' ? note : commandNotice}
        </div>
      )}
    </form>
  )
}
