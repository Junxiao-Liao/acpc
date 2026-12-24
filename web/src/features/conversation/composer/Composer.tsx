import { useState } from 'react'
import type { FormEvent, KeyboardEvent, ReactNode } from 'react'

import type { SessionCommand } from '../../../hosted/types'
import { STRINGS } from '../../../strings'
import { harnessQualifiedCommand } from '../slashCommands'
import { coarsePointer } from './composerCompletionUtils'
import { FileMentionPopup } from './FileMentionPopup'
import { SlashMenuPopup } from './SlashMenuPopup'
import { useComposerCompletions } from './useComposerCompletions'
import { useComposerCursor } from './useComposerCursor'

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
  control?: ReactNode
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
  placeholder = STRINGS.chat.composer.writeMessage,
  label = STRINGS.chat.composer.message,
  control,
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

  const keyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (completionKind !== undefined && !composing && !event.nativeEvent.isComposing) {
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
        dismissCompletion()
        return
      }
      if (completionCount > 0) {
        if (event.key === 'ArrowUp') {
          event.preventDefault()
          setSelected((current) => Math.max(0, current - 1))
          return
        }
        if (event.key === 'ArrowDown') {
          event.preventDefault()
          setSelected((current) => Math.min(completionCount - 1, current + 1))
          return
        }
      }
      if (event.key === 'Tab' && !event.shiftKey) {
        event.preventDefault()
        activateCompletion(false)
        return
      }
      if (event.key === 'Enter' && !event.shiftKey) {
        event.preventDefault()
        activateCompletion(true)
        return
      }
    }
    if (event.key !== 'Enter' || event.shiftKey || composing || event.nativeEvent.isComposing || coarsePointer()) return
    event.preventDefault()
    event.currentTarget.form?.requestSubmit()
  }

  return (
    <form className="composer" onSubmit={submit}>
      <label className="composer-label" htmlFor="composer-message">{label}</label>
      {control !== undefined && <div className="composer-control">{control}</div>}
      {commandNotice !== '' && <p className="conversation-notice" role="status">{commandNotice}</p>}
      <div className="composer-row">
        <div className="composer-input-wrap">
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
            rows={2}
            maxLength={3000}
            value={draft}
            placeholder={placeholder}
            aria-autocomplete={completionKind === undefined ? undefined : 'list'}
            aria-controls={completionKind === undefined ? undefined : listId}
            aria-expanded={completionKind === undefined ? undefined : true}
            aria-activedescendant={completionKind === undefined || completionCount === 0 ? undefined : `${listId}-${Math.min(selected, completionCount - 1)}`}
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
        </div>
        <button className="send-button" type="submit" disabled={disabled || sending || draft.trim() === ''}>
          {STRINGS.chat.composer.send}
        </button>
      </div>
    </form>
  )
}
