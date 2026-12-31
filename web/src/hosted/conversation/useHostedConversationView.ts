import { useEffect, useMemo, useState } from 'react'
import { useConversationParts } from '../../features/conversation/useConversationParts'
import { draftKey } from '../../features/conversation/useDraft'
import { pendingPermissions } from '../../features/decisions/approvals/permissions'
import { pendingForms } from '../../features/decisions/questions/questionFields'
import { useHosted } from '../auth/store'
import type { Conversation as Selection } from '../types'
import { hostedBoards, postToHostedBoard } from './hostedBoards'
import { hostedQuestions } from './hostedQuestions'
import { canResearch, canSwarm } from './offeredTasks'
import { useConversation } from './state/useConversation'
import { useHostedControlView } from './useHostedControlView'

export function useHostedConversationView(selection: Selection, onClosed: (id: string) => void) {
  const view = useConversation(selection, onClosed)
  const { liveEvents, everyEvent, rows, ready, closed } = view
  const identity = useHosted((state) => state.identity)
  const setIdentity = useHosted((state) => state.setIdentity)
  const conversationKey = draftKey(identity?.name ?? 'hosted', selection.kind, selection.id)
  const sharesBoards = canSwarm(selection) && selection.offline !== true
  const { id } = selection
  const boardSource = useMemo(
    () => (sharesBoards ? hostedBoards(id) : undefined),
    [sharesBoards, id],
  )
  const postToBoard = useMemo(
    () => (sharesBoards && !closed ? postToHostedBoard(id) : undefined),
    [sharesBoards, closed, id],
  )
  const parts = useConversationParts({
    conversationKey,
    id: selection.id,
    ready,
    liveEvents,
    everyEvent,
    rows,
    floor: view.floor,
    boardSource,
    postToBoard,
  })
  const [modelControlSignal, setModelControlSignal] = useState(0)

  const closePanel = parts.panel.close
  useEffect(() => {
    if (closed) closePanel()
  }, [closed, closePanel])

  const interactive = selection.kind !== 'cloud' && !closed
  const decided = interactive ? liveEvents : null
  const approvals = useMemo(() => (decided === null ? [] : pendingPermissions(decided)), [decided])
  const forms = useMemo(() => (decided === null ? [] : pendingForms(decided)), [decided])
  const questions = useMemo(
    () => hostedQuestions(selection, () => setIdentity(null)),
    [selection, setIdentity],
  )
  const controls = useHostedControlView({
    selection,
    closed,
    liveEvents,
    secretControls: view.secretControls,
    setModelControlSignal,
  })

  return {
    view,
    conversationKey,
    modelControlSignal,
    interactive,
    approvals,
    forms,
    questions,
    canResearch: canResearch(selection),
    canSwarm: canSwarm(selection),
    canSwitch: selection.kind === 'work' && selection.origin === 'local',
    ...parts,
    ...controls,
  }
}

export type HostedConversation = ReturnType<typeof useHostedConversationView>
