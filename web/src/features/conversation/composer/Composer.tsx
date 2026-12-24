import type { FormEvent, ReactNode } from 'react'
import { useState } from 'react'

import type { SessionCommand } from '../../../hosted/types'
import { STRINGS } from '../../../strings'
import { harnessQualifiedCommand } from '../slashCommands'
import { FileMentionPopup } from './FileMentionPopup'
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

  const keyDown = useComposerKeyDown({
    completionKind,
    completionCount,
    composing,
    setSelected,
    activateCompletion,
    dismissCompletion,
  })

  return (
    <form className="composer" onSubmit={submit}>
      <label className="composer-label" htmlFor="composer-message">
        {label}
      </label>
      {control !== undefined && <div className="composer-control">{control}</div>}
      {commandNotice !== '' && (
        <p className="conversation-notice" role="status">
          {commandNotice}
        </p>
      )}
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
          {completionKind === undefined ? (
            <textarea
              ref={areaRef}
              id="composer-message"
              rows={2}
              maxLength={3000}
              value={draft}
              placeholder={placeholder}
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
          ) : (
            <textarea
              ref={areaRef}
              id="composer-message"
              role="combobox"
              rows={2}
              maxLength={3000}
              value={draft}
              placeholder={placeholder}
              aria-autocomplete="list"
              aria-controls={listId}
              aria-expanded={true}
              aria-activedescendant={
                completionCount === 0
                  ? undefined
                  : `${listId}-${Math.min(selected, completionCount - 1)}`
              }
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
          )}
        </div>
        <button
          className="send-button"
          type="submit"
          disabled={disabled || sending || draft.trim() === ''}
        >
          {STRINGS.chat.composer.send}
        </button>
      </div>
    </form>
  )
}
