import { type RefObject, useEffect, useRef } from 'react'

export const coarsePointer = (): boolean => window.matchMedia('(pointer: coarse)').matches

let lastKey = ''

export function watchLastKey(): () => void {
  const watching = new AbortController()
  const { signal } = watching
  const options = { capture: true, signal }
  window.addEventListener(
    'keydown',
    ({ key }) => {
      lastKey = key
    },
    options,
  )
  window.addEventListener(
    'pointerdown',
    () => {
      lastKey = ''
    },
    options,
  )
  return () => watching.abort()
}

export const movedByTab = (): boolean => lastKey === 'Tab'

export const usedKeyboard = (): boolean => lastKey !== ''

export const focusIsLost = (): boolean =>
  document.activeElement === null || document.activeElement === document.body

export const expectsTyping = (): boolean => !coarsePointer() || usedKeyboard()

export function useFocusOnMount<Target extends HTMLElement>(): RefObject<Target | null> {
  const target = useRef<Target>(null)
  useEffect(() => {
    if (expectsTyping()) target.current?.focus({ preventScroll: true })
  }, [])
  return target
}
