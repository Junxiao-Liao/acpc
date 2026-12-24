import { useEffect } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import type { AttemptPreview } from '../types'

type NewChatCreationLifetimeOptions = {
  identity: string
  createdRef: { current: { id: string; requestId: string; text: string; title: string } | null }
  createIdRef: { current: string | null }
  creatingRef: { current: boolean }
  lifetimeRef: { current: AbortController | null }
  previewStreamRef: { current: EventSource | null }
  setFirstPreview: Dispatch<SetStateAction<AttemptPreview | null>>
}

export function useNewChatCreationLifetime({
  identity,
  createdRef,
  createIdRef,
  creatingRef,
  lifetimeRef,
  previewStreamRef,
  setFirstPreview,
}: NewChatCreationLifetimeOptions) {
  useEffect(() => {
    const controller = new AbortController()
    lifetimeRef.current = controller
    createdRef.current = null
    createIdRef.current = null
    creatingRef.current = false
    setFirstPreview(null)
    return () => {
      controller.abort()
      lifetimeRef.current = null
      createdRef.current = null
      creatingRef.current = false
      previewStreamRef.current?.close()
      previewStreamRef.current = null
    }
  }, [identity, createdRef, createIdRef, creatingRef, lifetimeRef, previewStreamRef, setFirstPreview])
}
