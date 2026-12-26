import { type RefObject, useCallback, useEffect, useLayoutEffect, useRef } from 'react'

import { expectsTyping, focusIsLost } from '../../../interface/focus'
import { watchOpenedAgain } from '../../navigation/useRoute'

export function useFocusWhenOpened(
  field: RefObject<HTMLElement | null>,
  { opened, resting }: { opened: boolean; resting: boolean },
): void {
  const focusedBefore = useRef<Element | null>(null)
  const waiting = useRef(true)
  const rested = useRef(resting)
  const focus = useCallback(() => {
    if (!resting && expectsTyping()) field.current?.focus({ preventScroll: true })
  }, [field, resting])

  useLayoutEffect(() => {
    focusedBefore.current = document.activeElement
  }, [])

  useEffect(() => {
    if (!opened || !waiting.current) return
    waiting.current = false
    const { activeElement } = document
    if ([null, document.body, focusedBefore.current].includes(activeElement)) focus()
  }, [opened, focus])

  useEffect(() => {
    const woke = rested.current && !resting
    rested.current = resting
    if (woke && focusIsLost()) focus()
  }, [resting, focus])

  useEffect(() => (opened ? watchOpenedAgain(focus) : undefined), [opened, focus])
}
