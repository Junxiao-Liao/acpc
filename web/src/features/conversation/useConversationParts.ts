import { useMemo, useState } from 'react'

import type { BoardSource, PostToBoard } from './boards/boardTypes'
import { useBoardsOf } from './boards/useBoardsOf'
import { createSessionChanges } from './changes/sessionChanges'
import { useConversationPanel } from './panel/useConversationPanel'
import type { TimelineSnapshot } from './timeline/timeline'
import { turnState } from './timeline/turnState'
import { useConversationScroll } from './useConversationScroll'
import { takeDraft, useDraft } from './useDraft'
import { useProjectedWorkers, useWorkerTreeRows } from './useProjectedWorkers'

export function useConversationParts({
  conversationKey,
  id,
  ready,
  liveEvents,
  everyEvent,
  rows,
  floor,
  boardSource,
  postToBoard,
}: Pick<TimelineSnapshot, 'liveEvents' | 'everyEvent' | 'rows' | 'floor'> & {
  conversationKey: string
  id: string
  ready: boolean
  boardSource?: BoardSource
  postToBoard?: PostToBoard
}) {
  const [draft, setDraft] = useDraft(conversationKey)
  const panel = useConversationPanel(conversationKey)
  const scroll = useConversationScroll(conversationKey, ready, rows)
  const turns = useMemo(() => turnState(liveEvents), [liveEvents])
  const workers = useProjectedWorkers(everyEvent)
  const [changesIn] = useState(createSessionChanges)
  const changes = useMemo(() => changesIn(everyEvent), [changesIn, everyEvent])
  const workerRows = useWorkerTreeRows(workers, id)

  const boards = useBoardsOf({
    conversationKey,
    events: everyEvent,
    everythingLoaded: ready && floor <= 1,
    source: ready ? boardSource : undefined,
    post: ready ? postToBoard : undefined,
    leadWorks: turns.active !== null,
  })

  const sendDraft = async (
    given: string | undefined,
    deliver: (text: string) => Promise<boolean>,
  ): Promise<boolean> => {
    const text = given ?? draft
    if (text.trim() === '') return false
    scroll.follow()
    const settle = takeDraft(conversationKey, text)
    const accepted = await deliver(text)
    settle(accepted)
    return accepted
  }

  return { draft, setDraft, sendDraft, panel, scroll, turns, workers, workerRows, changes, boards }
}
