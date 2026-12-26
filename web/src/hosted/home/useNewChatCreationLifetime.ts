import { useEffect } from 'react'

type NewChatCreationLifetimeOptions = {
  createdRef: { current: { id: string; requestId: string; text: string; title: string } | null }
  createIdRef: { current: string | null }
  creatingRef: { current: boolean }
  lifetimeRef: { current: AbortController | null }
}

export function useNewChatCreationLifetime({
  createdRef,
  createIdRef,
  creatingRef,
  lifetimeRef,
}: NewChatCreationLifetimeOptions) {
  useEffect(() => {
    const controller = new AbortController()
    lifetimeRef.current = controller
    createdRef.current = null
    createIdRef.current = null
    creatingRef.current = false
    return () => {
      controller.abort()
      lifetimeRef.current = null
      createdRef.current = null
      creatingRef.current = false
    }
  }, [createdRef, createIdRef, creatingRef, lifetimeRef])
}
