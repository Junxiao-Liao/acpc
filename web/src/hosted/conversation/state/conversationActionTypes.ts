import type { Dispatch, SetStateAction } from 'react'

import type { AttemptPreview, Conversation, SessionEvent } from '../../types'
import type { createTimeline } from '../../../features/conversation/timeline'

export type Ref<T> = { current: T }

export type ConversationActionContext = {
  kind: Conversation['kind']
  id: string
  closed: boolean
  closing: boolean
  previewStatus: AttemptPreview['status'] | null
  lifetimeRef: Ref<AbortController | null>
  readyRef: Ref<boolean>
  sendingRef: Ref<boolean>
  cursorRef: Ref<number>
  eventsRef: Ref<SessionEvent[]>
  promptRequestRef: Ref<{ text: string; id: string } | null>
  publishRef: Ref<(urgent?: boolean) => void>
  timeline: ReturnType<typeof createTimeline>
  setIdentity: (identity: null) => void
  setSending: Dispatch<SetStateAction<boolean>>
  setClosing: Dispatch<SetStateAction<boolean>>
  setNotice: Dispatch<SetStateAction<string | null>>
  setPreview: Dispatch<SetStateAction<AttemptPreview | null>>
  onClosed: (id: string) => void
}
