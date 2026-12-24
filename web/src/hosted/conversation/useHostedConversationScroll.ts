import { useEffect, useLayoutEffect, useRef, useState } from 'react'

const scrollPositions = new Map<string, number>()
const focusWanted = new Map<string, boolean>()

function restoreHostedScroll(
  region: HTMLDivElement,
  draftId: string,
  stickRef: { current: boolean },
) {
  const saved = scrollPositions.get(draftId)
  region.style.scrollBehavior = 'auto'
  if (saved !== undefined) {
    region.scrollTop = Math.min(saved, Math.max(0, region.scrollHeight - region.clientHeight))
    stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
  } else {
    region.scrollTop = region.scrollHeight
    stickRef.current = true
  }
  region.style.scrollBehavior = ''
  if (focusWanted.get(draftId) === true) document.getElementById('composer-message')?.focus()
}

export function useHostedConversationScroll(
  draftId: string,
  ready: boolean,
  rows: readonly unknown[],
  previewTrigger: unknown,
) {
  const scrollRef = useRef<HTMLDivElement>(null)
  const stickRef = useRef(true)
  const sentRef = useRef(false)
  const prependHeightRef = useRef<number | null>(null)
  const restoredRef = useRef(false)
  const lastRevisionRef = useRef<{ rows: readonly unknown[]; previewTrigger: unknown }>({
    rows,
    previewTrigger,
  })
  const [showJump, setShowJump] = useState(false)

  useLayoutEffect(() => {
    lastRevisionRef.current = { rows, previewTrigger }
    const region = scrollRef.current
    if (region === null) return
    if (prependHeightRef.current !== null) {
      region.style.scrollBehavior = 'auto'
      region.scrollTop += region.scrollHeight - prependHeightRef.current
      region.style.scrollBehavior = ''
      prependHeightRef.current = null
    } else if (!restoredRef.current && ready) {
      restoreHostedScroll(region, draftId, stickRef)
      restoredRef.current = true
    } else if (stickRef.current || sentRef.current) {
      region.scrollTop = region.scrollHeight
      setShowJump(false)
    } else {
      setShowJump(true)
    }
    sentRef.current = false
  }, [previewTrigger, ready, rows, draftId])

  useEffect(() => {
    restoredRef.current = false
    return () => {
      const region = scrollRef.current
      if (restoredRef.current && region !== null) scrollPositions.set(draftId, region.scrollTop)
      focusWanted.set(
        draftId,
        document.activeElement instanceof HTMLElement &&
          document.activeElement.id === 'composer-message',
      )
    }
  }, [draftId])

  const onScroll = () => {
    const region = scrollRef.current
    if (region === null || !restoredRef.current) return
    scrollPositions.set(draftId, region.scrollTop)
    stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
    setShowJump(!stickRef.current)
  }

  return {
    scrollRef,
    stickRef,
    sentRef,
    prependHeightRef,
    showJump,
    setShowJump,
    onScroll,
  }
}
