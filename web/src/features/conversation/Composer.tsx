import { useEffect, useId, useMemo, useRef, useState } from 'react'
import type { FormEvent, KeyboardEvent, ReactNode } from 'react'

import type { SessionCommand } from '../../hosted/types'
import { STRINGS } from '../../strings'
import {
  harnessQualifiedCommand,
  matchSlashCommands,
} from './slashCommands'
import type { SlashCommandMatch, SlashCommandSpec } from './slashCommands'

export type ComposerFileMatch = {
  path: string
  deprioritized?: boolean
}

export type ComposerBuiltinCommand = 'connect' | 'tiers' | 'bridge'

const BUILTIN_COMMANDS: Record<ComposerBuiltinCommand, SlashCommandSpec> = {
  connect: {
    name: '/connect',
    aliases: ['/harnesses', '/login'],
    description: STRINGS.chat.composer.builtinDescriptions.connect,
  },
  tiers: {
    name: '/tiers',
    aliases: ['/tier', '/fusion', '/model', '/effort'],
    description: STRINGS.chat.composer.builtinDescriptions.tiers,
  },
  bridge: {
    name: '/bridge',
    description: STRINGS.chat.composer.builtinDescriptions.bridge,
  },
}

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

type AtToken = {
  start: number
  end: number
  query: string
}

function coarsePointer(): boolean {
  return typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)').matches
}

function whitespace(char: string | undefined): boolean {
  return char !== undefined && /\s/u.test(char)
}

function atTokenAtCursor(text: string, cursor: number): AtToken | undefined {
  const position = Math.min(cursor, text.length)
  let start = 0
  for (let index = position - 1; index >= 0; index -= 1) {
    if (whitespace(text[index])) {
      start = index + 1
      break
    }
  }
  if (text[start] !== '@') return undefined
  let end = position
  while (end < text.length && !whitespace(text[end])) end += 1
  return { start, end, query: text.slice(start + 1, position) }
}

function slashLabel(item: SlashCommandMatch): string {
  const aliases = [...item.aliases]
  if (item.matchedAlias !== undefined) {
    const index = aliases.indexOf(item.matchedAlias)
    if (index >= 0) aliases.splice(index, 1)
    aliases.unshift(item.matchedAlias)
  }
  const base = aliases.length === 0 ? item.displayToken : `${item.displayToken} (${aliases.join(', ')})`
  return item.inputHint === undefined ? base : `${base} ${item.inputHint}`
}

function slashSource(item: SlashCommandMatch): string {
  const source = item.source
  return source.kind === 'builtin' ? STRINGS.common.brand : source.harness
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
  const areaRef = useRef<HTMLTextAreaElement>(null)
  const cursorRef = useRef(draft.length)
  const pendingCursorRef = useRef<number | null>(null)
  const [cursor, setCursor] = useState(draft.length)
  const [composing, setComposing] = useState(false)
  const [selected, setSelected] = useState(0)
  const [slashDismissed, setSlashDismissed] = useState<string | undefined>(undefined)
  const [fileDismissed, setFileDismissed] = useState<{ start: number; query: string } | undefined>(undefined)
  const [fileMatches, setFileMatches] = useState<ComposerFileMatch[]>([])
  const [filesLoading, setFilesLoading] = useState(false)
  const [commandNotice, setCommandNotice] = useState('')
  const listId = useId()

  useEffect(() => {
    const area = areaRef.current
    if (area === null) return
    area.style.height = '0px'
    area.style.height = `${Math.min(area.scrollHeight, 180)}px`
  }, [draft])

  useEffect(() => {
    const area = areaRef.current
    const pending = pendingCursorRef.current
    if (area !== null && pending !== null) {
      const position = Math.min(pending, draft.length)
      area.setSelectionRange(position, position)
      cursorRef.current = position
      setCursor(position)
      pendingCursorRef.current = null
      return
    }
    const position = Math.min(cursorRef.current, draft.length)
    cursorRef.current = position
    setCursor(position)
  }, [draft])

  const setDraftAtCursor = (value: string, position: number) => {
    pendingCursorRef.current = position
    setDraft(value)
  }

  const updateCursor = (area: HTMLTextAreaElement) => {
    cursorRef.current = area.selectionStart
    setCursor(area.selectionStart)
  }

  const builtinSpecs = useMemo(
    () => (builtinCommands ?? []).map((name) => BUILTIN_COMMANDS[name]),
    [builtinCommands],
  )
  const slashMatches = useMemo(() => {
    if (slashDismissed === draft) return []
    return matchSlashCommands(draft, builtinSpecs, slashCommands ?? [], harnessSlug ?? '')
  }, [builtinSpecs, draft, harnessSlug, slashCommands, slashDismissed])

  const atToken = useMemo(() => atTokenAtCursor(draft, cursor), [cursor, draft])
  const fileDismissedCurrent = atToken !== undefined
    && fileDismissed?.start === atToken.start
    && fileDismissed?.query === atToken.query
  const fileQueryActive = slashMatches.length === 0
    && atToken !== undefined
    && searchFiles !== undefined
    && !fileDismissedCurrent

  useEffect(() => {
    if (!fileQueryActive || atToken === undefined || searchFiles === undefined) {
      setFileMatches([])
      setFilesLoading(false)
      return
    }
    let cancelled = false
    setFileMatches([])
    setFilesLoading(true)
    const timer = window.setTimeout(() => {
      void searchFiles(atToken.query).then((matches) => {
        if (cancelled) return
        setFileMatches(matches)
        setFilesLoading(false)
      }).catch(() => {
        if (cancelled) return
        setFileMatches([])
        setFilesLoading(false)
      })
    }, 120)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [atToken?.start, atToken?.query, fileQueryActive, searchFiles])

  const visibleFileMatches = fileMatches.slice(0, 8)
  const fileOpen = fileQueryActive
  const completionKind: 'slash' | 'file' | undefined = slashMatches.length > 0
    ? 'slash'
    : fileOpen
      ? 'file'
      : undefined
  const completionCount = completionKind === 'slash'
    ? slashMatches.length
    : completionKind === 'file'
      ? visibleFileMatches.length
      : 0
  const completionKey = completionKind === undefined
    ? 'none'
    : completionKind === 'slash'
      ? `slash:${draft}`
      : `file:${atToken?.start ?? 0}:${atToken?.query ?? ''}`

  useEffect(() => {
    setSelected(0)
  }, [completionKey])

  useEffect(() => {
    setSelected((current) => completionCount === 0 ? 0 : Math.min(current, completionCount - 1))
  }, [completionCount])

  useEffect(() => {
    if (completionKind === undefined) return
    const element = document.getElementById(`${listId}-${selected}`)
    element?.scrollIntoView({ block: 'nearest' })
  }, [completionKey, completionKind, listId, selected])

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

  const acceptFile = (path: string) => {
    if (atToken === undefined) return
    const insertion = `@${path} `
    const suffix = draft.slice(atToken.end).replace(/^\s+/u, '')
    const value = `${draft.slice(0, atToken.start)}${insertion}${suffix}`
    const position = atToken.start + insertion.length
    setFileDismissed(undefined)
    setDraftAtCursor(value, position)
  }

  const activateCompletion = (execute: boolean) => {
    if (completionKind === 'slash') {
      const item = slashMatches[Math.min(selected, slashMatches.length - 1)]
      if (item === undefined) return
      if (execute) activateSlash(item)
      else fillSlash(item)
      return
    }
    if (completionKind === 'file') {
      const item = visibleFileMatches[Math.min(selected, visibleFileMatches.length - 1)]
      if (item !== undefined) acceptFile(item.path)
    }
  }

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (disabled || sending || draft.trim() === '') return
    const builtin = builtinSubmission()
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
        if (completionKind === 'slash') setSlashDismissed(draft)
        else if (atToken !== undefined) setFileDismissed({ start: atToken.start, query: atToken.query })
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

  const hasBuiltinSlash = slashMatches.some((item) => item.source.kind === 'builtin')
  const hasHarnessSlash = slashMatches.some((item) => item.source.kind === 'harness')
  const useSlashSections = draft === '/' && hasBuiltinSlash && hasHarnessSlash
  let slashSectionInserted = false
  const selectedSlash = completionKind === 'slash'
    ? slashMatches[Math.min(selected, slashMatches.length - 1)]
    : undefined
  const selectedFile = completionKind === 'file'
    ? visibleFileMatches[Math.min(selected, visibleFileMatches.length - 1)]
    : undefined

  return (
    <form className="composer" onSubmit={submit}>
      <label className="composer-label" htmlFor="composer-message">{label}</label>
      {control !== undefined && <div className="composer-control">{control}</div>}
      {commandNotice !== '' && <p className="conversation-notice" role="status">{commandNotice}</p>}
      <div className="composer-row">
        <div className="composer-input-wrap">
          {completionKind === 'slash' && (
            <div className="composer-completion" role="listbox" id={listId} aria-label={STRINGS.chat.composer.commandsLabel}>
              {slashMatches.map((item, index) => {
                const section = useSlashSections && !slashSectionInserted && item.source.kind === 'harness'
                if (section) slashSectionInserted = true
                return (
                  <div key={`${item.source.kind}:${item.source.index}`} className="completion-row-group">
                    {section && <div className="completion-section">{STRINGS.chat.composer.harnessCommandsLabel(slashSource(item))}</div>}
                    <button
                      type="button"
                      id={`${listId}-${index}`}
                      role="option"
                      aria-selected={selected === index}
                      data-highlighted={selected === index}
                      className="completion-row"
                      onMouseEnter={() => setSelected(index)}
                      onMouseDown={(event) => event.preventDefault()}
                      onClick={() => activateSlash(item)}
                    >
                      <span className="completion-token">{slashLabel(item)}</span>
                      <span className="completion-badge">{slashSource(item)}</span>
                      <span className="completion-description">{item.description ?? ''}</span>
                    </button>
                  </div>
                )
              })}
              <div className="completion-footer">
                {selectedSlash !== undefined && (
                  <div className="completion-detail">
                    {slashLabel(selectedSlash)} [{slashSource(selectedSlash)}]
                    {selectedSlash.description !== undefined && <div>{selectedSlash.description}</div>}
                  </div>
                )}
                <div className="popover-hint">{STRINGS.chat.composer.slashHint}</div>
              </div>
            </div>
          )}
          {completionKind === 'file' && (
            <div className="composer-completion" role="listbox" id={listId} aria-label={STRINGS.chat.composer.filesLabel}>
              {filesLoading && visibleFileMatches.length === 0 && (
                <div className="completion-status">{STRINGS.chat.composer.loadingFiles}</div>
              )}
              {!filesLoading && visibleFileMatches.length === 0 && (
                <div className="completion-status">{STRINGS.chat.composer.noFiles}</div>
              )}
              {visibleFileMatches.map((item, index) => (
                <button
                  type="button"
                  key={item.path}
                  id={`${listId}-${index}`}
                  role="option"
                  aria-selected={selected === index}
                  data-highlighted={selected === index}
                  className={item.deprioritized === true ? 'completion-row completion-file completion-deprioritized' : 'completion-row completion-file'}
                  onMouseEnter={() => setSelected(index)}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => acceptFile(item.path)}
                >
                  <span className="completion-path">{item.path}</span>
                </button>
              ))}
              <div className="completion-footer">
                {selectedFile !== undefined && <div className="completion-detail">{selectedFile.path}</div>}
                <div className="popover-hint">{STRINGS.chat.composer.fileHint}</div>
              </div>
            </div>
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
