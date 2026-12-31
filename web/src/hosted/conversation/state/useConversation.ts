import { useMemo } from 'react'

import type { ResearchRequest } from '../../../features/conversation/research/researchTypes'
import type { TimelineSnapshot } from '../../../features/conversation/timeline/timeline'
import type { PermissionDecision } from '../../../features/decisions/approvals/permissions'
import { STRINGS } from '../../../strings'
import { useHosted } from '../../auth/store'
import type { AttemptPreview, Conversation, ModelSearchResult, SessionControls } from '../../types'
import { canResearch } from '../offeredTasks'
import { useConversationActions } from './actions/useConversationActions'
import { researchPreviewRows } from './researchPreview'
import { useConversationStream } from './stream/useConversationStream'
import { useConversationControls } from './useConversationControls'
import { useConversationState } from './useConversationState'

type ConversationView = TimelineSnapshot & {
  ready: boolean
  notice: string | null
  missing: boolean
  reconnecting: boolean
  closed: boolean
  sending: boolean
  preview: AttemptPreview | null
  earlierHistoryUnavailable: boolean
  canLoadOlder: boolean
  loadingOlder: boolean
  loadOlder: () => void
  send: (text: string, research?: ResearchRequest) => Promise<boolean>
  decidePermission: (decisionId: string, decision: PermissionDecision) => Promise<boolean>
  stopTurn: (turnId: string) => Promise<boolean>
  withdrawMessage: (turnId: string) => Promise<boolean>
  switchHarness: (harness: string) => Promise<boolean>
  searchModels: (query: string) => Promise<ModelSearchResult>
  selectModel: (modelId: string) => Promise<boolean>
  selectMode: (modeId: string) => Promise<boolean>
  selectEffort: (thoughtLevel: string) => Promise<boolean>
  switchCloudTarget: (harness: string, model: string) => Promise<boolean>
  secretControls: SessionControls | null
}

export function useConversation(
  selection: Conversation,
  onClosed: (id: string) => void,
): ConversationView {
  const setIdentity = useHosted((state) => state.setIdentity)
  const kind = selection.kind
  const id = selection.id
  const state = useConversationState(id)

  useConversationStream({ kind, id, state, setIdentity })
  const { loadOlder, secretControls } = useConversationControls({
    kind,
    id,
    state,
    setIdentity,
  })
  const actions = useConversationActions({
    kind,
    id,
    closed: state.closed,
    canResearch: canResearch(selection),
    lifetimeRef: state.lifetimeRef,
    readyRef: state.readyRef,
    sendingRef: state.sendingRef,
    cursorRef: state.cursorRef,
    promptRequestRef: state.promptRequestRef,
    messageSentRef: state.messageSentRef,
    setIdentity,
    setSending: state.setSending,
    setNotice: state.setNotice,
    onClosed,
  })

  const missing =
    state.closed ||
    (state.notice === STRINGS.chat.conversation.conversationUnavailable &&
      state.snapshot.rows.length === 0)
  const reconnecting = state.notice === STRINGS.chat.conversation.reconnecting

  const { snapshot, preview } = state
  const rows = useMemo(() => {
    const running = researchPreviewRows(id, snapshot.liveEvents.at(-1)?.seq ?? 0, preview)
    return running.length === 0 ? snapshot.rows : [...snapshot.rows, ...running]
  }, [id, snapshot, preview])

  return {
    ...snapshot,
    rows,
    ready: state.ready,
    notice: reconnecting || missing ? null : state.notice,
    missing,
    reconnecting,
    closed: state.closed,
    sending: state.sending,
    preview,
    earlierHistoryUnavailable: state.earlierHistoryUnavailable,
    canLoadOlder: state.canLoadOlder,
    loadingOlder: state.loadingOlder,
    loadOlder,
    ...actions,
    secretControls,
  }
}
