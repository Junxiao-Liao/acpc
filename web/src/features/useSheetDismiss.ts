import type { RefObject } from 'react'
import { useEffect, useRef } from 'react'

export function useSheetDismiss(
  onClose: () => void,
  initialFocus?: RefObject<HTMLElement | null>,
): void {
  const closeRef = useRef(onClose)
  closeRef.current = onClose
  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null
    const target = initialFocus?.current
    target?.focus()
    const marker = `acpc-sheet-${Date.now()}-${Math.random()}`
    let pushed = false
    try {
      window.history.pushState({ acpcSheet: marker }, '')
      pushed = true
    } catch {
      pushed = false
    }
    let popped = false
    const popstate = () => {
      popped = true
      closeRef.current()
    }
    const keydown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') closeRef.current()
    }
    window.addEventListener('popstate', popstate)
    document.addEventListener('keydown', keydown)
    return () => {
      window.removeEventListener('popstate', popstate)
      document.removeEventListener('keydown', keydown)
      previous?.focus()
      const state = window.history.state as { acpcSheet?: string } | null
      if (pushed && !popped && state?.acpcSheet === marker) window.history.back()
    }
  }, [initialFocus])
}
