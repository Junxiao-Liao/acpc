import type { RefObject } from 'react'

type LoadedHistory = {
  canLoadOlder: boolean
  loadingOlder: boolean
  loadOlder: () => void
  atLatest: boolean
  returnToLatest: () => void
}

type ConversationScroll = {
  scrollRef: RefObject<HTMLDivElement | null>
  stickRef: RefObject<boolean>
  prependHeightRef: RefObject<number | null>
  showJump: boolean
  setShowJump: (shown: boolean) => void
}

export function olderControl(history: LoadedHistory, scroll: ConversationScroll) {
  if (!history.canLoadOlder) return undefined
  return {
    loading: history.loadingOlder,
    load: () => {
      scroll.prependHeightRef.current = scroll.scrollRef.current?.scrollHeight ?? null
      history.loadOlder()
    },
  }
}

export function jumpControl(history: LoadedHistory, scroll: ConversationScroll) {
  if (!scroll.showJump && history.atLatest) return undefined
  return {
    atLatest: history.atLatest,
    go: () => {
      history.returnToLatest()
      scroll.stickRef.current = true
      const area = scroll.scrollRef.current
      if (area !== null) area.scrollTop = area.scrollHeight
      scroll.setShowJump(false)
    },
  }
}
