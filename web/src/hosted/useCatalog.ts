import { useCallback, useEffect, useRef, useState } from 'react'

import { catalog, session, HostedError } from './api'
import type { Chat, Identity, Project } from './types'

export function useCatalog(setIdentity: (identity: Identity | null) => void) {
  const [projects, setProjects] = useState<Project[] | null>(null)
  const [chats, setChats] = useState<Chat[] | null>(null)
  const [catalogNotice, setCatalogNotice] = useState<string | null>(null)
  const lifetime = useRef<AbortController | null>(null)
  const trigger = useRef<(() => Promise<void>) | null>(null)

  const reload = useCallback(() => trigger.current?.() ?? Promise.resolve(), [])

  useEffect(() => {
    const controller = new AbortController()
    lifetime.current = controller
    const { signal } = controller
    let dirty = false
    let inFlight: Promise<void> | null = null
    let probing = false
    let lastProbe = 0
    const signedOut = () => {
      dirty = false
      controller.abort()
      setIdentity(null)
    }

    const load = async () => {
      while (dirty && !signal.aborted) {
        dirty = false
        try {
          const [newProjects, newChats] = await Promise.all([
            catalog<Project>('/api/cloud/projects', signal),
            catalog<Chat>('/api/cloud/chats', signal),
          ])
          if (signal.aborted) return
          if (!dirty) {
            setProjects(newProjects)
            setChats(newChats)
            setCatalogNotice(null)
          }
        } catch (error) {
          if (signal.aborted) return
          if (error instanceof HostedError && error.status === 401) {
            signedOut()
            return
          }
          if (!dirty) setCatalogNotice(error instanceof HostedError && error.status === 404 ? 'Hosted catalog unavailable.' : 'Could not load the catalog.')
        }
      }
    }

    const invalidate = (): Promise<void> => {
      if (signal.aborted) return Promise.resolve()
      dirty = true
      if (inFlight === null) {
        inFlight = Promise.resolve()
          .then(load)
          .finally(() => {
            inFlight = null
            if (dirty && !signal.aborted) void invalidate()
          })
      }
      return inFlight
    }

    trigger.current = invalidate
    void invalidate()
    const stream = new EventSource('/api/cloud/catalog/changes')
    const changed = () => {
      void invalidate()
    }
    stream.addEventListener('catalog_changed', changed)
    stream.onerror = () => {
      const now = Date.now()
      if (signal.aborted || probing || now - lastProbe < 1000) return
      lastProbe = now
      probing = true
      void session(signal)
        .catch((error: unknown) => {
          if (!signal.aborted && error instanceof HostedError && error.status === 401) signedOut()
        })
        .finally(() => {
          probing = false
        })
    }

    return () => {
      stream.removeEventListener('catalog_changed', changed)
      stream.onerror = null
      stream.close()
      controller.abort()
      if (lifetime.current === controller) lifetime.current = null
      if (trigger.current === invalidate) trigger.current = null
    }
  }, [setIdentity])

  return { projects, chats, catalogNotice, setCatalogNotice, reload, lifetime }
}
