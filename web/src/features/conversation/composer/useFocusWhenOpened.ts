import { type RefObject, useCallback, useEffect, useLayoutEffect, useRef } from 'react'

import { coarsePointer } from '../../../interface/focus'
import { watchOpenedAgain } from '../../navigation/useRoute'

export function useFocusWhenOpened(
  field: RefObject<HTMLElement | null>,
  { opened, resting }: { opened: boolean; resting: boolean },
): void {
  const focusedBefore = useRef<Element | null>(null)
  const waiting = useRef(true)
  const focus = useCallback(() => {
    if (!resting && !coarsePointer()) field.current?.focus({ preventScroll: true })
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

  useEffect(() => (opened ? watchOpenedAgain(focus) : undefined), [opened, focus])
}
