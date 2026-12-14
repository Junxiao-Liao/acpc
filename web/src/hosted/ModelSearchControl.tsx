import { useEffect, useState } from 'react'

import type { ModelSearchResult } from './types'

type Props = {
  currentModel?: string
  disabled?: boolean
  search: (query: string) => Promise<ModelSearchResult>
  onSelect: (modelId: string) => Promise<void>
}

export function ModelSearchControl({ currentModel, disabled, search, onSelect }: Props) {
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [result, setResult] = useState<ModelSearchResult | null>(null)
  const [loading, setLoading] = useState(false)
  const [busy, setBusy] = useState(false)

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
            setResult({ guidance: 'Model catalog unavailable.', matches: [], total_available: 0 })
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

  const choose = async (modelId: string) => {
    setBusy(true)
    try {
      await onSelect(modelId)
      setOpen(false)
      setQuery('')
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="inline-control" data-menu-keep>
      <button
        type="button"
        className="quiet-button"
        disabled={disabled}
        onClick={() => setOpen((value) => !value)}
      >
        Model: {currentModel ?? 'default'}
      </button>
      {open && (
        <div
          className="popover-panel"
          role="dialog"
          aria-label="Choose model"
          onKeyDown={(event) => {
            if (event.key === 'Escape') setOpen(false)
          }}
        >
          <label htmlFor="model-search-input">Search models</label>
          <input
            id="model-search-input"
            type="search"
            value={query}
            placeholder="Filter available models by name or ID..."
            onChange={(event) => setQuery(event.currentTarget.value)}
            autoFocus
          />
          {loading && <p className="popover-hint">Loading models...</p>}
          {!loading && result?.guidance && <p className="popover-hint">{result.guidance}</p>}
          {!loading && query.trim() !== '' && result !== null && result.matches.length === 0 && (
            <p className="popover-hint">No matching models.</p>
          )}
          {result !== null && result.matches.length > 0 && (
            <ul className="popover-list">
              {result.matches.map((model) => {
                const isCurrent = currentModel === model.id
                return (
                  <li key={model.id}>
                    <button
                      type="button"
                      className="nav-chat"
                      aria-current={isCurrent ? 'true' : undefined}
                      disabled={busy}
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
