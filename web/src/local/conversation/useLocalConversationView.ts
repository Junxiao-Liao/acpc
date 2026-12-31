import { useMemo, useState } from 'react'
import { useConversationParts } from '../../features/conversation/useConversationParts'
import { draftKey } from '../../features/conversation/useDraft'
import type { Continued } from '../api'
import { useRemoteControl } from '../remoteControl/useRemoteControl'
import { localBoards, useLocalBoardPosts } from './localBoards'
import { localQuestions } from './localQuestions'
import { useLocalConversationActions } from './useLocalConversationActions'
import { useLocalConversationControlView } from './useLocalConversationControlView'
import { useLocalConversationDecisions } from './useLocalConversationDecisions'
import { useLocalEvents } from './useLocalEvents'
import { useLocalSessionControls } from './useLocalSessionControls'

type LocalConversationViewOptions = {
  id: string
  active: boolean
  busy: boolean
  harnessSlug?: string
  onResume: () => Promise<Continued>
}

export function useLocalConversationView({
  id,
  active,
  busy,
  harnessSlug,
  onResume,
}: LocalConversationViewOptions) {
  const events = useLocalEvents(id)
  const draftId = draftKey('local', 'session', id)
  const boardSource = useMemo(() => localBoards(id), [id])
  const postToBoard = useLocalBoardPosts({ id, active, onResume })
  const parts = useConversationParts({
    ...events,
    conversationKey: draftId,
    id,
    boardSource,
    postToBoard,
  })
  const [notice, setNotice] = useState('')
  const [modelControlSignal, setModelControlSignal] = useState(0)
  const decisions = useLocalConversationDecisions(active, id, events.liveEvents)
  const questions = useMemo(() => localQuestions(id), [id])

  const remote = useRemoteControl(id, active, harnessSlug ?? '')
  const controlsState = useLocalSessionControls(id, active, setNotice)
  const actions = useLocalConversationActions({
    id,
    active,
    busy,
    setNotice,
    onResume,
    refreshControls: controlsState.refreshControls,
  })

  const controlView = useLocalConversationControlView({
    id,
    active,
    harnessSlug,
    liveEvents: events.liveEvents,
    controlsState,
    setModelControlSignal,
    openBridge: remote.start,
    onResume,
  })

  return {
    ...events,
    ...parts,
    questions,
    notice,
    modelControlSignal,
    remote,
    ...decisions,
    controlsState,
    actions,
    ...controlView,
  }
}

export type LocalConversationState = ReturnType<typeof useLocalConversationView>
