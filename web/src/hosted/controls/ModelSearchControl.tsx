import { useEffect, useRef, useState } from 'react'

import type { ModelSearchResult, SessionConfigChoice } from '../types'
import { STRINGS } from '../../strings'

type Props = {
  currentModel?: string
  currentEffort?: string
  effortOptions?: SessionConfigChoice[]
  disabled?: boolean
  search: (query: string) => Promise<ModelSearchResult>
  onSelect: (modelId: string) => Promise<boolean>
  onEffortSelect?: (thoughtLevel: string) => Promise<void>
  openSignal?: number
}

export function ModelSearchControl({
  currentModel,
  currentEffort,
  effortOptions = [],
  disabled,
  search,
  onSelect,
  onEffortSelect,
  openSignal,
}: Props) {
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [result, setResult] = useState<ModelSearchResult | null>(null)
  const [highlighted, setHighlighted] = useState(0)
  const [loading, setLoading] = useState(false)
  const [busy, setBusy] = useState(false)
  const rootRef = useRef<HTMLDivElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)

  useEffect(() => {
    if (openSignal !== undefined && openSignal > 0) setOpen(true)
  }, [openSignal])

  useEffect(() => {
    if (!open) return
    let active = true
    const delay = query.trim() === '' ? 0 : 120
    const timer = setTimeout(() => {
      setLoading(true)
      void search(query)
        .then((next) => {
          if (active) setResult(next)
        })
        .catch(() => {
          if (active) {
            setResult({ guidance: STRINGS.errors.modelCatalogUnavailable, matches: [], total_available: 0 })
          }
        })
        .finally(() => {
          if (active) setLoading(false)
        })
    }, delay)
    return () => {
      active = false
      clearTimeout(timer)
    }
  }, [open, query, search])

  useEffect(() => {
    setHighlighted(0)
  }, [open, query, result?.matches.length])

  useEffect(() => {
    if (!open) return
    const pointerDown = (event: PointerEvent) => {
      if (event.target instanceof Node && rootRef.current?.contains(event.target) !== true) setOpen(false)
    }
    document.addEventListener('pointerdown', pointerDown)
    return () => document.removeEventListener('pointerdown', pointerDown)
  }, [open])

  const matches = result?.matches ?? []
  const selectedIndex = Math.min(highlighted, Math.max(0, matches.length - 1))
  useEffect(() => {
    if (!open) return
    rootRef.current?.querySelector('[data-highlighted="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [open, selectedIndex])
  const currentEffortIndex = effortOptions.findIndex((option) => option.value === currentEffort)

  const choose = async (modelId: string) => {
    if (busy) return
    setBusy(true)
    try {
      if (await onSelect(modelId)) {
        setOpen(false)
        setQuery('')
        triggerRef.current?.focus()
      }
    } finally {
      setBusy(false)
    }
  }

  const chooseEffort = async (thoughtLevel: string) => {
    if (busy || onEffortSelect === undefined || thoughtLevel === currentEffort) return
    setBusy(true)
    try {
      await onEffortSelect(thoughtLevel)
    } finally {
      setBusy(false)
    }
  }

  const cycleEffort = (direction: number) => {
    if (effortOptions.length === 0) return
    const next = currentEffortIndex === -1
      ? direction === 1 ? 0 : effortOptions.length - 1
      : (currentEffortIndex + direction + effortOptions.length) % effortOptions.length
    void chooseEffort(effortOptions[next].value)
  }

  const trigger = STRINGS.chat.modelSearch.triggerLabel(currentModel, currentEffort)

  return (
    <div ref={rootRef} className="inline-control" data-menu-keep>
      <button
        type="button"
        className="quiet-button model-trigger"
        ref={triggerRef}
        disabled={disabled}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        {trigger}
      </button>
      {open && (
        <div
          className="popover-panel model-effort-popover"
          role="dialog"
          aria-label={STRINGS.chat.modelSearch.chooseModelAndEffort}
          onKeyDown={(event) => {
            if (event.key === 'Escape') {
              event.preventDefault()
              event.stopPropagation()
              setOpen(false)
              triggerRef.current?.focus()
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
      )}
    </div>
  )
}
