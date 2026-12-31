import { useEffect, useState } from 'react'

import { classNames } from '../../../interface/classNames'
import { expectsTyping } from '../../../interface/focus'
import { STRINGS } from '../../../strings'
import { ReplyCards } from '../../quotes/ReplyCards'
import { useQuotedReplies } from '../../quotes/useQuotedReplies'
import { useSwarmCommand } from '../boards/useSwarmCommand'
import { AddMenu } from './AddMenu'
import type { ComposerProps } from './composerTypes'
import { FileMentionPopup } from './FileMentionPopup'
import { ChosenPills } from './pills/ChosenPills'
import { SendButton } from './SendButton'
import { SlashMenuPopup } from './SlashMenuPopup'
import { useComposerCompletions } from './useComposerCompletions'
import { useComposerCursor } from './useComposerCursor'
import { useComposerKeyDown } from './useComposerKeyDown'
import { useFocusWhenOpened } from './useFocusWhenOpened'
import { useResearchCommand } from './useResearchCommand'
import { useSubmitMessage } from './useSubmitMessage'

export const COMPOSER_AREA_ID = 'composer-message'

const MESSAGE_BYTES = 4 * 1024 * 1024

const MAX_BYTES_OF_CHARACTER = 3

const isTooLong = (text: string): boolean =>
  text.length * MAX_BYTES_OF_CHARACTER > MESSAGE_BYTES &&
  new TextEncoder().encode(text).byteLength > MESSAGE_BYTES

const BOX = {
  usual: 'border-border-strong bg-surface focus-within:border-text-tertiary',
  temporary: 'border-text bg-surface',
  resting: 'border-border bg-surface',
}

const completingAttributes = (listId: string, selected: number, count: number) => ({
  role: 'combobox',
  'aria-autocomplete': 'list' as const,
  'aria-controls': listId,
  'aria-expanded': true,
  'aria-activedescendant':
    count === 0 ? undefined : `${listId}-${String(Math.min(selected, count - 1))}`,
})

const separated = (before: string): string =>
  before === '' || /\s$/.test(before) ? before : `${before} `

const problemShown = (found: string | undefined, tooLong: boolean, given: string | undefined) =>
  found ?? (tooLong ? STRINGS.chat.composer.tooLong : given)

export function Composer(props: ComposerProps) {
  const {
    draft: message,
    setDraft: setMessage,
    onSend,
    sending,
    disabled = false,
    canSend = true,
    placeholder = STRINGS.chat.composer.placeholder,
    research,
    tools,
    control,
    added = [],
    chosen = [],
    tone = 'usual',
    resting = false,
    focusOnOpen = false,
    turn,
    searchFiles,
  } = props
  const asked = useSwarmCommand(props.swarm, useResearchCommand(research, props.commands))
  const pills = [...asked.pills, ...chosen]
  const quotes = useQuotedReplies(message, setMessage, {
    fieldId: COMPOSER_AREA_ID,
    open: !disabled,
  })
  const { text: draft, setText: setDraft } = quotes
  const commands = quotes.replies.length > 0 ? undefined : asked.commands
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
  const tooLong = isTooLong(message)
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
  const rests = resting && message.trim() === '' && !wanted
  const note = problemShown(problem, tooLong, props.problem)

  useFocusWhenOpened(areaRef, { opened: focusOnOpen, resting })

  useEffect(() => {
    if (!resting) setWanted(false)
  }, [resting])

  const focusMessage = () => {
    if (expectsTyping()) areaRef.current?.focus()
  }

  const insert = (character: '@' | '/') => {
    const start = separated(draft.slice(0, cursor))
    setDraftAtCursor(`${start}${character}${draft.slice(cursor)}`, start.length + 1)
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
            matches={file.fileMatches}
            loading={file.filesLoading}
            notAllSearched={file.notAllSearched}
            selected={selected}
            setSelected={setSelected}
            acceptFile={file.acceptFile}
          />
        )}
        <ReplyCards {...quotes} />
        <textarea
          ref={areaRef}
          id={COMPOSER_AREA_ID}
          rows={1}
          value={draft}
          placeholder={asked.placeholder ?? placeholder}
          className={classNames(
            'field-sizing-content block max-h-[40dvh] min-h-7 w-full resize-none overflow-y-auto bg-transparent px-4.5 text-conversation leading-6 outline-none disabled:text-text-tertiary touch:text-[1rem]',
            rests ? 'min-w-0 flex-1 py-2' : 'pt-3.5 pb-1',
          )}
          {...(completionKind === undefined
            ? {}
            : completingAttributes(listId, selected, completionCount))}
          onChange={(event) => {
            updateCursor(event.currentTarget)
            clearProblem()
            setDraft(asked.typed(event.target.value))
          }}
          onSelect={(event) => updateCursor(event.currentTarget)}
          onClick={(event) => updateCursor(event.currentTarget)}
          onFocus={() => setWanted(resting)}
          onKeyDown={keyDown}
          onCompositionStart={() => setComposing(true)}
          onCompositionEnd={() => setComposing(false)}
          disabled={disabled}
        />
        {!rests && (
          <ChosenPills place="above" chosen={pills} research={research} onRemoved={focusMessage} />
        )}
        <div className={classNames('flex items-center gap-1', rests ? 'p-1.5' : 'px-2 pt-1 pb-2')}>
          {!rests && (
            <>
              <AddMenu
                areaRef={areaRef}
                disabled={disabled}
                canAddFile={searchFiles !== undefined}
                canAddCommand={slash.hasCommands && empty}
                others={[...asked.added, ...added]}
                insert={insert}
              />
              {tools}
              <ChosenPills
                place="beside"
                chosen={pills}
                research={research}
                onRemoved={focusMessage}
              />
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
