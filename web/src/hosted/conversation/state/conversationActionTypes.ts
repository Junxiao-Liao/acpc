import type { Dispatch, SetStateAction } from 'react'
import type { Conversation } from '../../types'
import type { SentMessage } from './cloudMessages'
import type { PendingPrompt } from './useConversationState'

export type Ref<T> = { current: T }

export type ConversationActionContext = {
  kind: Conversation['kind']
  id: string
  closed: boolean
  canResearch: boolean
  lifetimeRef: Ref<AbortController | null>
  readyRef: Ref<boolean>
  sendingRef: Ref<boolean>
  cursorRef: Ref<number>
  promptRequestRef: Ref<PendingPrompt | null>
  messageSentRef: Ref<(message: SentMessage) => void>
  setIdentity: (identity: null) => void
  setSending: Dispatch<SetStateAction<boolean>>
  setNotice: Dispatch<SetStateAction<string | null>>
  onClosed: (id: string) => void
}
