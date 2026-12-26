import { type MouseEvent, useCallback, useLayoutEffect, useRef, useState } from 'react'

type Place = { turn: string; offset: number }

const NEAR_END = 48

const places = new Map<string, Place>()

const turnsIn = (area: HTMLElement): HTMLElement[] => [
  ...area.querySelectorAll<HTMLElement>('[data-turn]'),
]

const distanceToEnd = (area: HTMLElement): number =>
  area.scrollHeight - area.scrollTop - area.clientHeight

function followsAfter(followed: boolean, moved: number, below: number): boolean {
  if (below <= 1) return true
  if (moved < -1) return false
  return followed || (moved > 1 && below <= NEAR_END)
}

function firstVisible(turns: readonly HTMLElement[], top: number): HTMLElement | undefined {
  let low = 0
  let high = turns.length - 1
  while (low < high) {
    const middle = Math.floor((low + high) / 2)
    if (turns[middle].getBoundingClientRect().bottom > top) high = middle
    else low = middle + 1
  }
  return turns[low]
}

function placeOf(area: HTMLElement): Place | null {
  const top = area.getBoundingClientRect().top
  const turn = firstVisible(turnsIn(area), top)
  return turn?.dataset.turn === undefined
    ? null
    : { turn: turn.dataset.turn, offset: turn.getBoundingClientRect().top - top }
}

function showPlace(area: HTMLElement, place: Place): boolean {
  const turn = turnsIn(area).find((candidate) => candidate.dataset.turn === place.turn)
  if (turn === undefined) return false
  const moved = () =>
    turn.getBoundingClientRect().top - area.getBoundingClientRect().top - place.offset
  area.scrollTop += moved()
  area.scrollTop += moved()
  return true
}

export function useConversationScroll(conversationKey: string, ready: boolean, rows: unknown) {
  const areaRef = useRef<HTMLDivElement>(null)
  const contentRef = useRef<HTMLDivElement>(null)
  const following = useRef(true)
  const lastTop = useRef(0)
  const restored = useRef(false)
  const belowView = useRef(0)
  const firstTurn = useRef<string | undefined>(undefined)
  const [away, setAway] = useState(false)

  const settle = useCallback(() => {
    const area = areaRef.current
    if (area === null || !restored.current) return
    if (following.current) area.scrollTop = area.scrollHeight
    lastTop.current = area.scrollTop
    setAway(!following.current && distanceToEnd(area) > NEAR_END)
  }, [])

  useLayoutEffect(() => {
    const area = areaRef.current
    if (area === null || !ready || restored.current) return
    restored.current = true
    const place = places.get(conversationKey)
    following.current = place === undefined || !showPlace(area, place)
    settle()
  }, [conversationKey, ready, settle])

  useLayoutEffect(() => {
    const area = areaRef.current
    if (area === null || rows === null) return
    const first = area.querySelector<HTMLElement>('[data-turn]')?.dataset.turn
    const place = places.get(conversationKey)
    const startsEarlier = firstTurn.current !== undefined && firstTurn.current !== first
    firstTurn.current = first
    if (!startsEarlier || following.current || place === undefined) return
    if (!showPlace(area, place))
      area.scrollTop = area.scrollHeight - area.clientHeight - belowView.current
    lastTop.current = area.scrollTop
  }, [conversationKey, rows])

  useLayoutEffect(() => {
    const observer = new ResizeObserver(settle)
    if (areaRef.current !== null) observer.observe(areaRef.current)
    if (contentRef.current !== null) observer.observe(contentRef.current)
    return () => observer.disconnect()
  }, [settle])

  const onScroll = useCallback(() => {
    const area = areaRef.current
    if (area === null || !restored.current) return
    const moved = area.scrollTop - lastTop.current
    const below = distanceToEnd(area)
    following.current = followsAfter(following.current, moved, below)
    if (Math.abs(moved) > 1) lastTop.current = area.scrollTop
    belowView.current = below
    setAway(!following.current && below > NEAR_END)
    const place = following.current ? null : placeOf(area)
    if (place === null) places.delete(conversationKey)
    else places.set(conversationKey, place)
  }, [conversationKey])

  const follow = useCallback(() => {
    following.current = true
    settle()
  }, [settle])

  const onClick = useCallback((event: MouseEvent) => {
    const opens = event.target instanceof Element && event.target.closest('[aria-expanded]')
    if (opens) following.current = false
  }, [])

  return { areaRef, contentRef, away, onScroll, onClick, follow }
}

export type ConversationScroll = ReturnType<typeof useConversationScroll>
