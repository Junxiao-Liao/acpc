import { type RefObject, useEffect, useState } from 'react'

const focusIsLost = (): boolean =>
  document.activeElement === null || document.activeElement === document.body

export function useShownDecision({
  ids,
  focusDecisionId,
  headingRef,
  onFocusConsumed,
}: {
  ids: readonly string[]
  focusDecisionId: string | null
  headingRef: RefObject<HTMLHeadingElement | null>
  onFocusConsumed?: () => void
}) {
  const [chosenId, setChosenId] = useState<string | null>(null)
  const [skippedFocus, setSkippedFocus] = useState<string | null>(null)
  const asked = focusDecisionId !== null && ids.includes(focusDecisionId)
  const answered = focusDecisionId !== null && !asked && skippedFocus !== focusDecisionId
  const position = Math.max(0, ids.indexOf(asked ? focusDecisionId : (chosenId ?? '')))
  const shownId = answered ? undefined : ids[position]

  useEffect(() => {
    if (!asked) return
    setChosenId(focusDecisionId)
    headingRef.current?.focus()
    onFocusConsumed?.()
  }, [asked, focusDecisionId, headingRef, onFocusConsumed])

  useEffect(() => {
    if (shownId !== undefined && focusIsLost()) headingRef.current?.focus({ preventScroll: true })
  }, [shownId, headingRef])

  return {
    position,
    answered,
    showOthers: () => setSkippedFocus(focusDecisionId),
    show: (next: number) => setChosenId(ids[next]),
  }
}
