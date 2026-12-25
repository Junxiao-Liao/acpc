import { type KeyboardEvent, useEffect, useRef } from 'react'

const REVIEW_GUARD_MS = 350

const STEPS: Readonly<Record<string, number>> = {
  ArrowLeft: -1,
  ArrowUp: -1,
  ArrowRight: 1,
  ArrowDown: 1,
}

const CONFIRMS = new Set(['Enter', ' '])

const answersIn = (card: HTMLElement): HTMLElement[] => [
  ...card.querySelectorAll<HTMLElement>('[data-answer]:not(:disabled)'),
]

const isControl = (target: EventTarget): boolean =>
  target instanceof HTMLElement &&
  target.closest('button, input, [role=radio], [role=checkbox]') !== null

export function useCardKeys(shownId: string | undefined) {
  const guardedUntil = useRef(0)
  useEffect(() => {
    if (shownId !== undefined) guardedUntil.current = performance.now() + REVIEW_GUARD_MS
  }, [shownId])

  const onPointerDownCapture = () => {
    guardedUntil.current = 0
  }

  const onKeyDownCapture = (event: KeyboardEvent<HTMLElement>) => {
    const tooEarly = event.repeat || performance.now() < guardedUntil.current
    if (!CONFIRMS.has(event.key) || !tooEarly || !isControl(event.target)) return
    event.preventDefault()
    event.stopPropagation()
  }

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const step = STEPS[event.key]
    const target = event.target as HTMLElement
    const answers = answersIn(event.currentTarget)
    const index = answers.indexOf(target)
    if (step === undefined || answers.length === 0 || (index < 0 && target.tagName !== 'H2')) return
    event.preventDefault()
    const next = index < 0 ? 0 : Math.min(answers.length - 1, Math.max(0, index + step))
    answers[next].focus()
  }

  return { onPointerDownCapture, onKeyDownCapture, onKeyDown }
}
