import { useEffect, useLayoutEffect, useRef, useState } from 'react'

const scrollPositions = new Map<string, number>()
const focusWanted = new Map<string, boolean>()

export function useHostedConversationScroll(draftId: string, ready: boolean, rows: readonly unknown[], previewTrigger: unknown) {
  const scrollRef = useRef<HTMLDivElement>(null)
  const stickRef = useRef(true)
  const sentRef = useRef(false)
  const prependHeightRef = useRef<number | null>(null)
  const restoredRef = useRef(false)
  const [showJump, setShowJump] = useState(false)

  useLayoutEffect(() => {
    const region = scrollRef.current
    if (region === null) return
    if (prependHeightRef.current !== null) {
      region.style.scrollBehavior = 'auto'
      region.scrollTop += region.scrollHeight - prependHeightRef.current
      region.style.scrollBehavior = ''
      prependHeightRef.current = null
    } else if (!restoredRef.current && ready) {
      const saved = scrollPositions.get(draftId)
      if (saved !== undefined) {
        region.style.scrollBehavior = 'auto'
        region.scrollTop = Math.min(saved, Math.max(0, region.scrollHeight - region.clientHeight))
        region.style.scrollBehavior = ''
        stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
      } else {
        region.style.scrollBehavior = 'auto'
        region.scrollTop = region.scrollHeight
        region.style.scrollBehavior = ''
        stickRef.current = true
      }
      restoredRef.current = true
      if (focusWanted.get(draftId) === true) document.getElementById('composer-message')?.focus()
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
      focusWanted.set(draftId, document.activeElement instanceof HTMLElement && document.activeElement.id === 'composer-message')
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
