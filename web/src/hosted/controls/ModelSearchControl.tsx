import { useEffect, useRef, useState } from 'react'
import { STRINGS } from '../../strings'
import type { ModelSearchResult, SessionConfigChoice } from '../types'
import { ModelSearchPopover } from './ModelSearchPopover'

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
  const highlightKey = `${open}\0${query}\0${result?.matches.length ?? 0}`
  const [highlightedState, setHighlightedState] = useState({ key: highlightKey, index: 0 })
  const highlighted = highlightedState.key === highlightKey ? highlightedState.index : 0
  const setHighlighted = (next: number | ((current: number) => number)) => {
    setHighlightedState((current) => {
      const base = current.key === highlightKey ? current.index : 0
      const index = typeof next === 'function' ? next(base) : next
      return { key: highlightKey, index }
    })
  }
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
            setResult({
              guidance: STRINGS.errors.modelCatalogUnavailable,
              matches: [],
              total_available: 0,
            })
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
    if (!open) return
    const pointerDown = (event: PointerEvent) => {
      if (event.target instanceof Node && rootRef.current?.contains(event.target) !== true)
        setOpen(false)
    }
    document.addEventListener('pointerdown', pointerDown)
    return () => document.removeEventListener('pointerdown', pointerDown)
  }, [open])

  const matches = result?.matches ?? []
  const selectedIndex = Math.min(highlighted, Math.max(0, matches.length - 1))
  useEffect(() => {
    if (!open) return
    rootRef.current
      ?.querySelector(`#model-search-option-${selectedIndex}`)
      ?.scrollIntoView({ block: 'nearest' })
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
    const next =
      currentEffortIndex === -1
        ? direction === 1
          ? 0
          : effortOptions.length - 1
        : (currentEffortIndex + direction + effortOptions.length) % effortOptions.length
    void chooseEffort(effortOptions[next].value)
  }

  const trigger = STRINGS.chat.modelSearch.triggerLabel(currentModel, currentEffort)
  const close = () => {
    setOpen(false)
    triggerRef.current?.focus()
  }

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
        <ModelSearchPopover
          query={query}
          setQuery={setQuery}
          result={result}
          matches={matches}
          selectedIndex={selectedIndex}
          loading={loading}
          busy={busy}
          currentModel={currentModel}
          currentEffort={currentEffort}
          effortOptions={effortOptions}
          setHighlighted={setHighlighted}
          close={close}
          choose={choose}
          chooseEffort={chooseEffort}
          cycleEffort={cycleEffort}
        />
      )}
    </div>
  )
}
