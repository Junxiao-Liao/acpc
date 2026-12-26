import { type RefObject, useEffect, useEffectEvent, useRef } from 'react'

import { Button } from '../../../interface/actions/Button'
import { STRINGS } from '../../../strings'

export type ConversationHistory = {
  floor: number
  canLoadOlder: boolean
  loadingOlder: boolean
  loadOlder: () => void
}

const LOAD_AHEAD = '600px 0px 0px 0px'

function useLoadAhead(
  { floor, canLoadOlder, loadingOlder, loadOlder }: ConversationHistory,
  area: RefObject<HTMLElement | null>,
) {
  const start = useRef<HTMLDivElement>(null)
  const askedAt = useRef<number | null>(null)
  const load = useEffectEvent(loadOlder)
  useEffect(() => {
    if (start.current === null || !canLoadOlder || loadingOlder || askedAt.current === floor) return
    const watcher = new IntersectionObserver(
      (entries) => {
        if (!entries.some(({ isIntersecting }) => isIntersecting)) return
        watcher.disconnect()
        askedAt.current = floor
        load()
      },
      { root: area.current, rootMargin: LOAD_AHEAD },
    )
    watcher.observe(start.current)
    return () => watcher.disconnect()
  }, [area, canLoadOlder, floor, loadingOlder])
  return start
}

export function EarlierMessages({
  history,
  area,
  text,
}: {
  history: ConversationHistory
  area: RefObject<HTMLElement | null>
  text?: string
}) {
  const start = useLoadAhead(history, area)
  if (history.canLoadOlder)
    return (
      <div ref={start} className="flex justify-center pb-4">
        <Button
          variant="ghost"
          size="small"
          working={history.loadingOlder}
          onClick={history.loadOlder}
        >
          {STRINGS.chat.history.loadOlder}
        </Button>
      </div>
    )
  if (text === undefined) return null
  return <p className="pb-4 text-center text-note text-text-tertiary">{text}</p>
}
