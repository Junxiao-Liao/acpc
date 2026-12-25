import { type RefObject, useEffect, useRef } from 'react'

export const focusIsLost = (): boolean =>
  document.activeElement === null || document.activeElement === document.body

export function useBackCloses(onClose: () => void, enabled: boolean): void {
  const closeRef = useRef(onClose)
  closeRef.current = onClose
  useEffect(() => {
    if (!enabled) return
    const marker = `acpc-panel-${Date.now()}-${Math.random()}`
    window.history.pushState({ acpcPanel: marker }, '')
    let left = false
    const back = () => {
      left = true
      closeRef.current()
    }
    window.addEventListener('popstate', back)
    return () => {
      window.removeEventListener('popstate', back)
      const state = window.history.state as { acpcPanel?: string } | null
      if (!left && state?.acpcPanel === marker) window.history.back()
    }
  }, [enabled])
}

export function usePanelFocus(
  panel: RefObject<HTMLElement | null>,
  onClose: () => void,
  enabled: boolean,
): void {
  const closeRef = useRef(onClose)
  closeRef.current = onClose
  useEffect(() => {
    if (!enabled) return
    const previous = document.activeElement
    panel.current?.focus()
    const keydown = (event: KeyboardEvent) => {
      const target = event.target
      const inside =
        target === document.body ||
        (target instanceof Node && panel.current?.contains(target) === true)
      if (event.key === 'Escape' && !event.defaultPrevented && inside) closeRef.current()
    }
    document.addEventListener('keydown', keydown)
    return () => {
      document.removeEventListener('keydown', keydown)
      if (focusIsLost() && previous instanceof HTMLElement) previous.focus()
    }
  }, [enabled, panel])
}
