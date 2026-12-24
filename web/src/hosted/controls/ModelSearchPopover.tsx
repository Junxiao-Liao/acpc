import type { Dispatch, KeyboardEvent, SetStateAction } from 'react'
import { useEffect, useRef } from 'react'

import { STRINGS } from '../../strings'
import type { ModelSearchResult, SessionConfigChoice } from '../types'

type ModelSearchPopoverProps = {
  query: string
  setQuery: Dispatch<SetStateAction<string>>
  result: ModelSearchResult | null
  matches: ModelSearchResult['matches']
  selectedIndex: number
  loading: boolean
  busy: boolean
  currentModel: string | undefined
  currentEffort: string | undefined
  effortOptions: SessionConfigChoice[]
  setHighlighted: Dispatch<SetStateAction<number>>
  close: () => void
  choose: (modelId: string) => Promise<void>
  chooseEffort: (thoughtLevel: string) => Promise<void>
  cycleEffort: (direction: number) => void
}

function handlePopoverKeyDown(
  event: KeyboardEvent<HTMLDivElement>,
  matches: ModelSearchResult['matches'],
  selectedIndex: number,
  setHighlighted: Dispatch<SetStateAction<number>>,
  close: () => void,
  choose: (modelId: string) => Promise<void>,
  cycleEffort: (direction: number) => void,
) {
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    close()
    return
  }
  if ((event.key === 'ArrowDown' || event.key === 'ArrowUp') && matches.length > 0) {
    event.preventDefault()
    const direction = event.key === 'ArrowDown' ? 1 : -1
    setHighlighted((current) => (current + direction + matches.length) % matches.length)
    return
  }
  if (
    (event.key === 'ArrowLeft' || event.key === 'ArrowRight') &&
    !(event.target instanceof HTMLInputElement)
  ) {
    event.preventDefault()
    cycleEffort(event.key === 'ArrowRight' ? 1 : -1)
    return
  }
  const active = matches[selectedIndex]
  if (event.key === 'Enter' && event.target instanceof HTMLInputElement && active !== undefined) {
    event.preventDefault()
    void choose(active.id)
  }
}

function handleInputKeyDown(
  event: KeyboardEvent<HTMLInputElement>,
  cycleEffort: (direction: number) => void,
) {
  if (
    event.key === 'ArrowRight' &&
    event.currentTarget.selectionStart === event.currentTarget.value.length
  ) {
    event.preventDefault()
    cycleEffort(1)
  }
  if (event.key === 'ArrowLeft' && event.currentTarget.selectionStart === 0) {
    event.preventDefault()
    cycleEffort(-1)
  }
}

export function ModelSearchPopover({
  query,
  setQuery,
  result,
  matches,
  selectedIndex,
  loading,
  busy,
  currentModel,
  currentEffort,
  effortOptions,
  setHighlighted,
  close,
  choose,
  chooseEffort,
  cycleEffort,
}: ModelSearchPopoverProps) {
  const inputRef = useRef<HTMLInputElement>(null)
  useEffect(() => {
    inputRef.current?.focus()
  }, [])
  return (
    <div
      className="popover-panel model-effort-popover"
      role="dialog"
      aria-label={STRINGS.chat.modelSearch.chooseModelAndEffort}
      onKeyDown={(event) =>
        handlePopoverKeyDown(
          event,
          matches,
          selectedIndex,
          setHighlighted,
          close,
          choose,
          cycleEffort,
        )
      }
    >
      <label htmlFor="model-search-input">{STRINGS.chat.modelSearch.searchModels}</label>
      <input
        ref={inputRef}
        id="model-search-input"
        type="search"
        role="combobox"
        aria-autocomplete="list"
        aria-expanded="true"
        aria-controls="model-search-results"
        aria-activedescendant={
          matches[selectedIndex] === undefined ? undefined : `model-search-option-${selectedIndex}`
        }
        value={query}
        placeholder={STRINGS.chat.modelSearch.filterPlaceholder}
        onChange={(event) => setQuery(event.currentTarget.value)}
        onKeyDown={(event) => handleInputKeyDown(event, cycleEffort)}
      />
      {effortOptions.length > 0 && (
        <fieldset className="effort-control" aria-label={STRINGS.chat.modelSearch.thoughtEffort}>
          <span className="effort-label">{STRINGS.chat.modelSearch.effort}</span>
          {effortOptions.map((option) => (
            <button
              key={option.value}
              type="button"
              className={option.value === currentEffort ? undefined : 'quiet-button'}
              aria-pressed={option.value === currentEffort}
              disabled={busy}
              title={option.description}
              onClick={() => void chooseEffort(option.value)}
            >
              {option.name}
            </button>
          ))}
        </fieldset>
      )}
      {loading && (
        <p className="popover-hint loading-state">{STRINGS.chat.modelSearch.loadingModels}</p>
      )}
      {!loading && result?.guidance && <p className="popover-hint">{result.guidance}</p>}
      {!loading && query.trim() !== '' && result !== null && result.matches.length === 0 && (
        <p className="popover-hint">{STRINGS.chat.modelSearch.noMatchingModels}</p>
      )}
      {matches.length > 0 && (
        <div
          className="popover-list"
          id="model-search-results"
          role="listbox"
          aria-label={STRINGS.chat.modelSearch.matchingModels}
        >
          {matches.map((model, index) => {
            const isCurrent = currentModel === model.id
            return (
              <button
                key={model.id}
                id={`model-search-option-${index}`}
                type="button"
                role="option"
                aria-selected={isCurrent}
                className="nav-chat"
                data-selected={index === selectedIndex || undefined}
                data-highlighted={index === selectedIndex || undefined}
                aria-current={isCurrent ? 'true' : undefined}
                disabled={busy}
                onMouseEnter={() => setHighlighted(index)}
                onClick={() => void choose(model.id)}
              >
                {isCurrent && '● '}
                <strong>{model.name}</strong> <span className="muted-inline">{model.id}</span>
              </button>
            )
          })}
        </div>
      )}
    </div>
  )
}
