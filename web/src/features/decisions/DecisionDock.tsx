import type { KeyboardEvent, ReactNode } from 'react'
import { useEffect, useRef, useState } from 'react'

import { STRINGS } from '../../strings'

export type DecisionDockItem = {
  id: string
  title: string
  origin: string
  scope?: string
  details?: string
  body: ReactNode
}

export function DecisionDock({
  items,
  focusDecisionId,
  onFocusConsumed,
}: {
  items: DecisionDockItem[]
  focusDecisionId?: string | null
  onFocusConsumed?: () => void
}) {
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [showOthersFor, setShowOthersFor] = useState<string | null | undefined>(undefined)
  const showOthers = showOthersFor === focusDecisionId
  const titleRef = useRef<HTMLHeadingElement>(null)
  const reviewGuardUntil = useRef(0)
  const reviewedId = useRef<string | null>(null)
  const focusAvailable =
    focusDecisionId !== null &&
    focusDecisionId !== undefined &&
    items.some((item) => item.id === focusDecisionId)
  const focusMissing = focusDecisionId !== null && focusDecisionId !== undefined && !focusAvailable

  useEffect(() => {
    if (focusAvailable) {
      setSelectedId(focusDecisionId ?? null)
      return
    }
    if (focusMissing && !showOthers) return
    setSelectedId((current) =>
      current !== null && items.some((item) => item.id === current)
        ? current
        : (items[0]?.id ?? null),
    )
  }, [items, focusAvailable, focusDecisionId, focusMissing, showOthers])

  const activeId = selectedId ?? items[0]?.id ?? null
  useEffect(() => {
    if (focusAvailable && activeId === focusDecisionId) {
      titleRef.current?.focus()
      onFocusConsumed?.()
    }
  }, [focusAvailable, focusDecisionId, activeId, onFocusConsumed])

  useEffect(() => {
    if (activeId !== null && reviewedId.current !== activeId) {
      reviewedId.current = activeId
      reviewGuardUntil.current = Date.now() + 350
    }
  }, [activeId])

  if (items.length === 0 && focusDecisionId == null) return null

  const guardKeys = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key !== 'Enter' && event.key !== ' ') return
    if (
      !(event.target instanceof HTMLElement) ||
      event.target.closest('button,input,select') === null
    )
      return
    if (event.repeat || Date.now() < reviewGuardUntil.current) {
      event.preventDefault()
      event.stopPropagation()
    }
  }

  if (focusMissing && !showOthers) {
    return (
      <section className="decision-dock" aria-label={STRINGS.chat.decisions.pendingDecisions}>
        <h2 className="decision-title">{STRINGS.chat.decisions.noLongerPending}</h2>
        <p className="decision-details">{STRINGS.chat.decisions.mayHaveResolved}</p>
        {items.length > 0 && (
          <button
            type="button"
            className="quiet-button"
            onClick={() => setShowOthersFor(focusDecisionId)}
          >
            {STRINGS.chat.decisions.showOtherPending}
          </button>
        )}
      </section>
    )
  }

  if (items.length === 0) return null
  const currentIndex = Math.max(
    0,
    items.findIndex((item) => item.id === activeId),
  )
  const current = items[currentIndex]
  return (
    <section
      className="decision-dock"
      aria-label={STRINGS.chat.decisions.pendingDecisions}
      onKeyDownCapture={guardKeys}
    >
      <header className="decision-dock-header">
        <div>
          <strong>{STRINGS.chat.decisions.needsReview(currentIndex + 1, items.length)}</strong>
          <span className="decision-origin">
            {current.origin}
            {current.scope !== undefined ? STRINGS.chat.decisions.scope(current.scope) : ''}
          </span>
        </div>
        {items.length > 1 && (
          <button
            type="button"
            className="quiet-button"
            onClick={() => setSelectedId(items[(currentIndex + 1) % items.length].id)}
          >
            {STRINGS.chat.decisions.next}
          </button>
        )}
      </header>
      <h2 ref={titleRef} tabIndex={-1} className="decision-title">
        {current.title}
      </h2>
      {current.details !== undefined && <p className="decision-details">{current.details}</p>}
      {current.body}
    </section>
  )
}
