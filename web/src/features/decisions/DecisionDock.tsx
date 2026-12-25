import type { KeyboardEvent, ReactNode } from 'react'
import { useEffect, useRef, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'

export type DecisionDockItem = {
  id: string
  title: string
  origin?: string
  body: ReactNode
}

const CARD =
  'mb-3 max-h-[55dvh] overflow-y-auto rounded-card border border-border-strong bg-surface p-4 shadow-composer'

const REVIEW_GUARD_MS = 350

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
      reviewGuardUntil.current = Date.now() + REVIEW_GUARD_MS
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
      <section className={CARD} aria-label={STRINGS.chat.decisions.pendingDecisions}>
        <h2 className="font-medium">{STRINGS.chat.decisions.noLongerPending}</h2>
        {items.length > 0 && (
          <Button size="small" className="mt-3" onClick={() => setShowOthersFor(focusDecisionId)}>
            {STRINGS.chat.decisions.showOtherPending}
          </Button>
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
      className={CARD}
      aria-label={STRINGS.chat.decisions.pendingDecisions}
      onKeyDownCapture={guardKeys}
    >
      <header className="mb-3 flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <h2 ref={titleRef} tabIndex={-1} className="font-medium outline-none wrap-anywhere">
            {current.title}
          </h2>
          {current.origin !== undefined && (
            <p className="text-meta text-text-tertiary">{current.origin}</p>
          )}
        </div>
        {items.length > 1 && (
          <div className="-my-1 flex shrink-0 items-center gap-1 text-meta text-text-tertiary">
            <span className="tabular-nums">
              {STRINGS.chat.decisions.position(currentIndex + 1, items.length)}
            </span>
            <Button
              variant="ghost"
              size="small"
              onClick={() => setSelectedId(items[(currentIndex + 1) % items.length].id)}
            >
              {STRINGS.chat.decisions.next}
            </Button>
          </div>
        )}
      </header>
      {current.body}
    </section>
  )
}
