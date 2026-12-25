import { useMemo, useState } from 'react'

import { createSessionChanges } from './changes/sessionChanges'
import { useConversationPanel } from './panel/useConversationPanel'
import type { TimelineSnapshot } from './timeline/timeline'
import { turnState } from './timeline/turnState'
import { useConversationScroll } from './useConversationScroll'
import { useDraft } from './useDraft'
import { useProjectedWorkers, useWorkerTreeRows } from './useProjectedWorkers'
import { useRememberedFocus } from './useRememberedFocus'

export function useConversationParts({
  conversationKey,
  id,
  ready,
  liveEvents,
  everyEvent,
  rows,
}: Pick<TimelineSnapshot, 'liveEvents' | 'everyEvent' | 'rows'> & {
  conversationKey: string
  id: string
  ready: boolean
}) {
  const [draft, setDraft] = useDraft(conversationKey)
  const panel = useConversationPanel(conversationKey)
  const scroll = useConversationScroll(conversationKey, ready, rows)
  useRememberedFocus(conversationKey, ready)
  const turns = useMemo(() => turnState(liveEvents), [liveEvents])
  const workers = useProjectedWorkers(everyEvent)
  const [changesIn] = useState(createSessionChanges)
  const changes = useMemo(() => changesIn(everyEvent), [changesIn, everyEvent])
  const workerRows = useWorkerTreeRows(workers, id)
  return { draft, setDraft, panel, scroll, turns, workers, workerRows, changes }
}
