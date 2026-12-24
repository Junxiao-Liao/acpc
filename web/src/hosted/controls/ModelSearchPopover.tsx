import type { Dispatch, SetStateAction } from 'react'

import type { ModelSearchResult, SessionConfigChoice } from '../types'
import { STRINGS } from '../../strings'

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
  return (
    <div
      className="popover-panel model-effort-popover"
      role="dialog"
      aria-label={STRINGS.chat.modelSearch.chooseModelAndEffort}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault()
          event.stopPropagation()
          close()
          return
        }
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
          if (matches.length === 0) return
          event.preventDefault()
          const direction = event.key === 'ArrowDown' ? 1 : -1
          setHighlighted((current) => (current + direction + matches.length) % matches.length)
          return
        }
        if ((event.key === 'ArrowLeft' || event.key === 'ArrowRight') && !(event.target instanceof HTMLInputElement)) {
          event.preventDefault()
          cycleEffort(event.key === 'ArrowRight' ? 1 : -1)
          return
        }
        if (event.key === 'Enter' && event.target instanceof HTMLInputElement && matches[selectedIndex] !== undefined) {
          event.preventDefault()
          void choose(matches[selectedIndex].id)
        }
      }}
    >
      <label htmlFor="model-search-input">{STRINGS.chat.modelSearch.searchModels}</label>
      <input
        id="model-search-input"
        type="search"
        role="combobox"
        aria-autocomplete="list"
        aria-expanded="true"
        aria-controls="model-search-results"
        aria-activedescendant={matches[selectedIndex] === undefined ? undefined : `model-search-option-${selectedIndex}`}
        value={query}
        placeholder={STRINGS.chat.modelSearch.filterPlaceholder}
        onChange={(event) => setQuery(event.currentTarget.value)}
        onKeyDown={(event) => {
          if (event.key === 'ArrowRight' && event.currentTarget.selectionStart === event.currentTarget.value.length) {
            event.preventDefault()
            cycleEffort(1)
          }
          if (event.key === 'ArrowLeft' && event.currentTarget.selectionStart === 0) {
            event.preventDefault()
            cycleEffort(-1)
          }
        }}
        autoFocus
      />
      {effortOptions.length > 0 && (
        <div className="effort-control" role="group" aria-label={STRINGS.chat.modelSearch.thoughtEffort}>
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
        </div>
      )}
      {loading && <p className="popover-hint loading-state">{STRINGS.chat.modelSearch.loadingModels}</p>}
      {!loading && result?.guidance && <p className="popover-hint">{result.guidance}</p>}
      {!loading && query.trim() !== '' && result !== null && result.matches.length === 0 && (
        <p className="popover-hint">{STRINGS.chat.modelSearch.noMatchingModels}</p>
      )}
      {matches.length > 0 && (
        <ul className="popover-list" id="model-search-results" role="listbox" aria-label={STRINGS.chat.modelSearch.matchingModels}>
          {matches.map((model, index) => {
            const isCurrent = currentModel === model.id
            return (
              <li key={model.id} id={`model-search-option-${index}`} role="option" aria-selected={isCurrent}>
                <button
                  type="button"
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
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
