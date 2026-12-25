import type { Dispatch, SetStateAction } from 'react'
import type { Timeline } from '../../../features/conversation/timeline/timeline'
import type { AttemptPreview, Conversation, SessionEvent } from '../../types'

export type Ref<T> = { current: T }

export type ConversationActionContext = {
  kind: Conversation['kind']
  id: string
  closed: boolean
  canResearch: boolean
  previewStatus: AttemptPreview['status'] | null
  lifetimeRef: Ref<AbortController | null>
  readyRef: Ref<boolean>
  sendingRef: Ref<boolean>
  cursorRef: Ref<number>
  eventsRef: Ref<readonly SessionEvent[]>
  promptRequestRef: Ref<{ text: string; id: string } | null>
  publishRef: Ref<(urgent?: boolean) => void>
  timeline: Timeline
  setIdentity: (identity: null) => void
  setSending: Dispatch<SetStateAction<boolean>>
  setNotice: Dispatch<SetStateAction<string | null>>
  setPreview: Dispatch<SetStateAction<AttemptPreview | null>>
  onClosed: (id: string) => void
}
