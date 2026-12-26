import { TextQuote } from 'lucide-react'
import type { RefObject } from 'react'

import { Button } from '../../interface/actions/Button'
import { classNames } from '../../interface/classNames'
import { coarsePointer } from '../../interface/focus'
import { POPUP_SURFACE } from '../../interface/overlays/popupStyles'
import { STRINGS } from '../../strings'
import { useCurrentTarget } from './replyTarget'
import { type SelectedExcerpt, useSelectedExcerpt } from './useSelectedExcerpt'

const BUTTON_ROOM = 48

const EDGE = 56

function placeOf({ left, top, bottom }: SelectedExcerpt, area: HTMLElement | null) {
  const visibleTop = area?.scrollTop ?? 0
  const below = coarsePointer() || top - visibleTop < BUTTON_ROOM
  return {
    left: Math.min(Math.max(left, EDGE), (area?.clientWidth ?? 0) - EDGE),
    top: below ? bottom + 8 : top - 8,
    translate: below ? '-50%' : '-50% -100%',
  }
}

export function ReplyToSelection({
  area,
  onReply,
}: {
  area: RefObject<HTMLElement | null>
  onReply?: () => void
}) {
  const take = useCurrentTarget()
  const [excerpt, forget] = useSelectedExcerpt(area, take !== undefined)
  if (take === undefined || excerpt === null) return null
  return (
    <div
      style={placeOf(excerpt, area.current)}
      className={classNames(POPUP_SURFACE, 'absolute z-10 select-none p-0.5')}
    >
      <Button
        size="small"
        variant="ghost"
        icon={TextQuote}
        onPointerDown={(event) => event.preventDefault()}
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => {
          document.getSelection()?.removeAllRanges()
          forget()
          onReply?.()
          take(excerpt.text)
        }}
      >
        {STRINGS.chat.quotes.reply}
      </Button>
    </div>
  )
}
