import { useEffect, useState } from 'react'

import { classNames } from '../../../interface/classNames'
import { STRINGS } from '../../../strings'
import { AddMenu } from './AddMenu'
import { ChosenPill } from './ChosenPill'
import { coarsePointer } from './composerCompletionUtils'
import type { ComposerProps } from './composerTypes'
import { FileMentionPopup } from './FileMentionPopup'
import { SendButton } from './SendButton'
import { SlashMenuPopup } from './SlashMenuPopup'
import { useComposerCompletions } from './useComposerCompletions'
import { useComposerCursor } from './useComposerCursor'
import { useComposerKeyDown } from './useComposerKeyDown'
import { useSubmitMessage } from './useSubmitMessage'

export const COMPOSER_AREA_ID = 'composer-message'

const MESSAGE_BYTES = 64 * 1024

const MAX_BYTES_OF_CHARACTER = 3

const exceedsBytes = (text: string, limit: number): boolean =>
  text.length * MAX_BYTES_OF_CHARACTER > limit && new TextEncoder().encode(text).byteLength > limit

const BOX = {
  usual: 'border-border-strong bg-surface focus-within:border-text-tertiary',
  temporary: 'border-text bg-surface',
  resting: 'border-border bg-surface',
}

export function Composer(props: ComposerProps) {
  const {
    draft,
    setDraft,
    onSend,
    sending,
    disabled = false,
    canSend = true,
    maxBytes = MESSAGE_BYTES,
    placeholder = STRINGS.chat.composer.placeholder,
    tools,
    control,
    added = [],
    chosen = [],
    tone = 'usual',
    resting = false,
    focusOnOpen = false,
    turn,
    commands,
    searchFiles,
  } = props
  const [composing, setComposing] = useState(false)
  const [wanted, setWanted] = useState(false)
  const { areaRef, cursor, setDraftAtCursor, updateCursor } = useComposerCursor(draft, setDraft)
  const completions = useComposerCompletions({
    draft,
    cursor,
    setDraft,
    setDraftAtCursor,
    onSend,
    commands,
    searchFiles,
  })
  const { listId, selected, setSelected, completionKind, completionCount, slash, file } =
    completions
  const tooLong = exceedsBytes(draft, maxBytes)
  const blocked = disabled || sending || tooLong || !canSend
  const { submit, problem, clearProblem } = useSubmitMessage({
    draft,
    setDraft,
    onSend,
    commands,
    blocked,
    slash,
  })
  const keyDown = useComposerKeyDown({ ...completions, composing })
  const empty = draft.trim() === ''
  const rests = resting && empty && !wanted
  const note = problem ?? (tooLong ? STRINGS.chat.composer.tooLong : props.problem)

  useEffect(() => {
    if (focusOnOpen && !coarsePointer()) areaRef.current?.focus()
  }, [focusOnOpen, areaRef])

  useEffect(() => {
    if (!resting) setWanted(false)
  }, [resting])

  const insert = (character: '@' | '/') => {
    const before = draft.slice(0, cursor)
    const start = before === '' || /\s$/.test(before) ? before : `${before} `
    setDraftAtCursor(`${start}${character}${draft.slice(cursor)}`, start.length + 1)
  }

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
      <label className="sr-only" htmlFor={COMPOSER_AREA_ID}>
        {STRINGS.chat.composer.message}
      </label>
      <div
        className={classNames(
          'relative rounded-composer border transition-colors',
          rests ? BOX.resting : classNames(BOX[tone], 'shadow-composer'),
          rests && 'flex items-center',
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
          id={COMPOSER_AREA_ID}
          rows={1}
          value={draft}
          placeholder={placeholder}
          className={classNames(
            'field-sizing-content block max-h-[40dvh] min-h-7 w-full resize-none overflow-y-auto bg-transparent px-4.5 text-conversation leading-6 outline-none disabled:text-text-tertiary touch:text-[1rem]',
            rests ? 'min-w-0 flex-1 py-2' : 'pt-3.5 pb-1',
          )}
          {...completing}
          onChange={(event) => {
            updateCursor(event.currentTarget)
            clearProblem()
            setDraft(event.target.value)
          }}
          onSelect={(event) => updateCursor(event.currentTarget)}
          onClick={(event) => updateCursor(event.currentTarget)}
          onFocus={() => setWanted(resting)}
          onKeyDown={keyDown}
          onCompositionStart={() => setComposing(true)}
          onCompositionEnd={() => setComposing(false)}
          disabled={disabled}
        />
        <div className={classNames('flex items-center gap-1', rests ? 'p-1.5' : 'px-2 pt-1 pb-2')}>
          {!rests && (
            <>
              <AddMenu
                areaRef={areaRef}
                disabled={disabled}
                canAddFile={searchFiles !== undefined}
                canAddCommand={slash.hasCommands && empty}
                others={added}
                insert={insert}
              />
              {tools}
              {chosen.map((thing) => (
                <ChosenPill key={thing.id} {...thing} />
              ))}
              <div className="min-w-0 flex-1" />
              {control}
            </>
          )}
          <SendButton empty={empty} disabled={blocked} sending={sending} turn={turn} />
        </div>
      </div>
      <p role="status" className="px-4 pt-2 text-center text-note text-text-secondary empty:hidden">
        {note}
      </p>
    </form>
  )
}
