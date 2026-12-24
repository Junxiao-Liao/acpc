import { useMemo } from 'react'
import type { TimelineRow } from '../../../features/conversation/timeline'
import type { PermissionDecision } from '../../auth/permissions'
import { useHosted } from '../../auth/store'
import type {
  AttemptPreview,
  Conversation,
  ModelSearchResult,
  SessionControls,
  SessionEvent,
} from '../../types'
import { useConversationActions } from './actions/useConversationActions'
import { useConversationStream } from './stream/useConversationStream'
import { useConversationControls } from './useConversationControls'
import { useConversationState } from './useConversationState'

export type ConversationView = {
  events: SessionEvent[]
  liveEvents: SessionEvent[]
  workerEvents: readonly SessionEvent[]
  rows: readonly TimelineRow[]
  ready: boolean
  notice: string | null
  closed: boolean
  sending: boolean
  closing: boolean
  preview: AttemptPreview | null
  earlierHistoryUnavailable: boolean
  canLoadOlder: boolean
  loadingOlder: boolean
  atLatest: boolean
  loadOlder: () => void
  returnToLatest: () => void
  send: (text: string) => Promise<boolean>
  closeChat: () => Promise<void>
  decidePermission: (decisionId: string, decision: PermissionDecision) => Promise<boolean>
  stopTurn: (turnId: string) => Promise<boolean>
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
  const { loadOlder, returnToLatest, secretControls } = useConversationControls({
    kind,
    id,
    state,
    setIdentity,
  })
  const {
    send,
    closeChat,
    decidePermission,
    stopTurn,
    switchHarness,
    searchModels,
    selectModel,
    selectEffort,
    selectMode,
    switchCloudTarget,
  } = useConversationActions({
    kind,
    id,
    closed: state.closed,
    closing: state.closing,
    previewStatus: state.preview?.status ?? null,
    lifetimeRef: state.lifetimeRef,
    readyRef: state.readyRef,
    sendingRef: state.sendingRef,
    cursorRef: state.cursorRef,
    eventsRef: state.eventsRef,
    promptRequestRef: state.promptRequestRef,
    publishRef: state.publishRef,
    timeline: state.timeline,
    setIdentity,
    setSending: state.setSending,
    setClosing: state.setClosing,
    setNotice: state.setNotice,
    setPreview: state.setPreview,
    onClosed,
  })

  const liveEvents = useMemo(
    () => [...state.controlEvents, ...state.events],
    [state.controlEvents, state.events],
  )

  return {
    events: state.events,
    liveEvents,
    workerEvents: state.workerEvents,
    rows: state.rows,
    ready: state.ready,
    notice: state.notice,
    closed: state.closed,
    sending: state.sending,
    closing: state.closing,
    preview: state.preview,
    earlierHistoryUnavailable: state.earlierHistoryUnavailable,
    canLoadOlder: state.canLoadOlder,
    loadingOlder: state.loadingOlder,
    atLatest: state.atLatest,
    loadOlder,
    returnToLatest,
    send,
    closeChat,
    decidePermission,
    stopTurn,
    switchHarness,
    searchModels,
    selectModel,
    selectEffort,
    selectMode,
    switchCloudTarget,
    secretControls,
  }
}
