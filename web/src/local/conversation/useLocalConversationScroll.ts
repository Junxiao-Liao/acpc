import { useEffect, useLayoutEffect, useRef, useState } from 'react'

const scrollPositions = new Map<string, number>()
const focusWanted = new Map<string, boolean>()

function restoreLocalScroll(
  region: HTMLDivElement,
  draftId: string,
  stickRef: { current: boolean },
) {
  const saved = scrollPositions.get(draftId)
  region.style.scrollBehavior = 'auto'
  if (saved === undefined) {
    region.scrollTop = region.scrollHeight
    stickRef.current = true
  } else {
    region.scrollTop = Math.min(saved, Math.max(0, region.scrollHeight - region.clientHeight))
    stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
  }
  region.style.scrollBehavior = ''
  if (focusWanted.get(draftId) === true) document.getElementById('composer-message')?.focus()
}

export function useLocalConversationScroll(
  draftId: string,
  ready: boolean,
  rows: readonly unknown[],
) {
  const [showJump, setShowJump] = useState(false)
  const scrollRef = useRef<HTMLDivElement>(null)
  const stickRef = useRef(true)
  const restoredForRef = useRef<string | null>(null)
  const prependHeightRef = useRef<number | null>(null)
  const lastRowsRef = useRef<readonly unknown[]>(rows)

  useLayoutEffect(() => {
    lastRowsRef.current = rows
    const region = scrollRef.current
    if (region === null) return
    if (restoredForRef.current !== draftId) {
      prependHeightRef.current = null
      if (ready) {
        restoreLocalScroll(region, draftId, stickRef)
        restoredForRef.current = draftId
      }
      return
    }
    if (prependHeightRef.current !== null) {
      region.style.scrollBehavior = 'auto'
      region.scrollTop += region.scrollHeight - prependHeightRef.current
      region.style.scrollBehavior = ''
      prependHeightRef.current = null
      return
    }
    if (stickRef.current) region.scrollTop = region.scrollHeight
  }, [ready, rows, draftId])

  useEffect(() => {
    return () => {
      const region = scrollRef.current
      if (restoredForRef.current === draftId && region !== null)
        scrollPositions.set(draftId, region.scrollTop)
      focusWanted.set(
        draftId,
        document.activeElement instanceof HTMLElement &&
          document.activeElement.id === 'composer-message',
      )
    }
  }, [draftId])

  const saveScroll = () => {
    const region = scrollRef.current
    if (region === null || restoredForRef.current !== draftId) return
    scrollPositions.set(draftId, region.scrollTop)
    stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
    setShowJump(!stickRef.current)
  }

  return {
    showJump,
    setShowJump,
    scrollRef,
    stickRef,
    prependHeightRef,
    saveScroll,
  }
}
