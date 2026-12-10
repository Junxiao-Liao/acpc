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
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (!open) return
    let active = true
    void search(query)
      .then((next) => {
        if (active) setResult(next)
      })
      .catch(() => {
        if (active) setResult({ guidance: 'Model catalog unavailable.', matches: [], total_available: 0 })
      })
    return () => {
      active = false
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
    <div className="inline-control">
      <button type="button" className="quiet-button" disabled={disabled} onClick={() => setOpen((value) => !value)}>
        Model: {currentModel ?? 'default'}
      </button>
      {open && (
        <div className="popover-panel" role="dialog" aria-label="Choose model on search">
          <label htmlFor="model-search-input">Search models</label>
          <input
            id="model-search-input"
            type="search"
            value={query}
            placeholder="Type model name or ID..."
            onChange={(event) => setQuery(event.currentTarget.value)}
            autoFocus
          />
          {result?.guidance && <p className="popover-hint">{result.guidance}</p>}
          {query.trim() !== '' && result !== null && result.matches.length === 0 && (
            <p className="popover-hint">No matching models.</p>
          )}
          {result !== null && result.matches.length > 0 && (
            <ul className="popover-list">
              {result.matches.map((model) => (
                <li key={model.id}>
                  <button
                    type="button"
                    className="nav-chat"
                    disabled={busy}
                    onClick={() => void choose(model.id)}
                  >
                    <strong>{model.name}</strong> <span className="muted-inline">{model.id}</span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  )
}
