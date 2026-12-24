import { useCallback, useEffect, useRef, useState } from 'react'
import type { Dispatch, RefObject, SetStateAction } from 'react'

import { catalogCursor, catalogPage, session, HostedError } from './api'
import type { Chat, Identity, Project } from '../types'
import { STRINGS } from '../../strings'

function mergeById<T extends { id: string }>(current: T[] | null, page: T[]): T[] {
  const merged = new Map<string, T>()
  for (const item of page) merged.set(item.id, item)
  for (const item of current ?? []) if (!merged.has(item.id)) merged.set(item.id, item)
  return [...merged.values()].sort((a, b) => {
    const left = a as { created_at_ms?: number }
    const right = b as { created_at_ms?: number }
    const time = (right.created_at_ms ?? 0) - (left.created_at_ms ?? 0)
    return time !== 0 ? time : b.id.localeCompare(a.id)
  })
}

function appendPage<T extends { id: string }>(current: T[] | null, page: T[]): T[] {
  const seen = new Set((current ?? []).map((item) => item.id))
  return [...(current ?? []), ...page.filter((item) => !seen.has(item.id))]
}

type CatalogSyncOptions = {
  setIdentity: (identity: Identity | null) => void
  setProjects: Dispatch<SetStateAction<Project[] | null>>
  setChats: Dispatch<SetStateAction<Chat[] | null>>
  setCatalogNotice: Dispatch<SetStateAction<string | null>>
  setStaleOlder: Dispatch<SetStateAction<boolean>>
  setHasMoreChats: Dispatch<SetStateAction<boolean>>
  setHasMoreProjects: Dispatch<SetStateAction<boolean>>
  lifetime: RefObject<AbortController | null>
  trigger: RefObject<(() => Promise<void>) | null>
  projectCursor: RefObject<string | null>
  chatCursor: RefObject<string | null>
  projectMore: RefObject<boolean>
  chatMore: RefObject<boolean>
  olderLoaded: RefObject<boolean>
}

function useCatalogSync({
  setIdentity,
  setProjects,
  setChats,
  setCatalogNotice,
  setStaleOlder,
  setHasMoreChats,
  setHasMoreProjects,
  lifetime,
  trigger,
  projectCursor,
  chatCursor,
  projectMore,
  chatMore,
  olderLoaded,
}: CatalogSyncOptions) {
  useEffect(() => {
    const controller = new AbortController()
    lifetime.current = controller
    const { signal } = controller
    let dirty = false
    let inFlight: Promise<void> | null = null
    let probing = false
    let lastProbe = 0
    let initialLoad = true

    const load = async () => {
      while (dirty && !signal.aborted) {
        dirty = false
        try {
          const [newProjects, newChats] = await Promise.all([
            catalogPage<Project>('/api/cloud/projects', { signal }),
            catalogPage<Chat>('/api/cloud/chats', { signal }),
          ])
          if (signal.aborted) return
          setProjects((current) => mergeById(current, newProjects))
          setChats((current) => mergeById(current, newChats))
          projectCursor.current = newProjects.length === 0 ? null : catalogCursor(newProjects[newProjects.length - 1])
          chatCursor.current = newChats.length === 0 ? null : catalogCursor(newChats[newChats.length - 1])
          projectMore.current = newProjects.length === 50
          chatMore.current = newChats.length === 50
          setHasMoreProjects(projectMore.current)
          setHasMoreChats(chatMore.current)
          setStaleOlder((current) => current || (!initialLoad && olderLoaded.current && (projectMore.current || chatMore.current)))
          initialLoad = false
          setCatalogNotice(null)
        } catch (error) {
          if (signal.aborted) return
          if (error instanceof HostedError && error.status === 401) {
            setIdentity(null)
            return
          }
          setCatalogNotice(error instanceof HostedError && error.status === 404 ? STRINGS.errors.hosted.catalogUnavailable : STRINGS.errors.hosted.catalogLoadFailed)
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
    const changed = () => void invalidate()
    stream.addEventListener('catalog_changed', changed)
    stream.onerror = () => {
      const now = Date.now()
      if (signal.aborted || probing || now - lastProbe < 1000) return
      lastProbe = now
      probing = true
      void session(signal)
        .catch((error: unknown) => {
          if (!signal.aborted && error instanceof HostedError && error.status === 401) setIdentity(null)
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
  }, [
    setIdentity,
    setProjects,
    setChats,
    setCatalogNotice,
    setStaleOlder,
    setHasMoreChats,
    setHasMoreProjects,
    lifetime,
    trigger,
    projectCursor,
    chatCursor,
    projectMore,
    chatMore,
    olderLoaded,
  ])
}

export function useCatalog(setIdentity: (identity: Identity | null) => void) {
  const [projects, setProjects] = useState<Project[] | null>(null)
  const [chats, setChats] = useState<Chat[] | null>(null)
  const [catalogNotice, setCatalogNotice] = useState<string | null>(null)
  const [staleOlder, setStaleOlder] = useState(false)
  const [hasMoreChats, setHasMoreChats] = useState(false)
  const [hasMoreProjects, setHasMoreProjects] = useState(false)
  const [projectChatMore, setProjectChatMore] = useState<Record<string, boolean>>({})
  const lifetime = useRef<AbortController | null>(null)
  const trigger = useRef<(() => Promise<void>) | null>(null)
  const projectCursor = useRef<string | null>(null)
  const chatCursor = useRef<string | null>(null)
  const projectMore = useRef(true)
  const chatMore = useRef(true)
  const projectChatCursors = useRef(new Map<string, string | null>())
  const olderLoaded = useRef(false)

  const authFailure = useCallback((error: unknown): boolean => {
    if (error instanceof HostedError && error.status === 401) {
      setIdentity(null)
      return true
    }
    return false
  }, [setIdentity])

  const reload = useCallback(() => trigger.current?.() ?? Promise.resolve(), [])

  useCatalogSync({
    setIdentity,
    setProjects,
    setChats,
    setCatalogNotice,
    setStaleOlder,
    setHasMoreChats,
    setHasMoreProjects,
    lifetime,
    trigger,
    projectCursor,
    chatCursor,
    projectMore,
    chatMore,
    olderLoaded,
  })

  const loadMoreProjects = useCallback(async () => {
    const signal = lifetime.current?.signal
    if (!projectMore.current || signal === undefined || signal.aborted) return
    try {
      const page = await catalogPage<Project>('/api/cloud/projects', { before: projectCursor.current, signal })
      if (signal.aborted) return
      setProjects((current) => appendPage(current, page))
      olderLoaded.current = true
      projectMore.current = page.length === 50
      setHasMoreProjects(projectMore.current)
      if (page.length > 0) projectCursor.current = catalogCursor(page[page.length - 1])
    } catch (error) {
      if (!authFailure(error)) setCatalogNotice(STRINGS.errors.hosted.loadMoreProjects)
    }
  }, [authFailure])

  const loadMoreChats = useCallback(async () => {
    const signal = lifetime.current?.signal
    if (!chatMore.current || signal === undefined || signal.aborted) return
    try {
      const page = await catalogPage<Chat>('/api/cloud/chats', { before: chatCursor.current, signal })
      if (signal.aborted) return
      setChats((current) => appendPage(current, page))
      olderLoaded.current = true
      chatMore.current = page.length === 50
      setHasMoreChats(chatMore.current)
      if (page.length > 0) chatCursor.current = catalogCursor(page[page.length - 1])
    } catch (error) {
      if (!authFailure(error)) setCatalogNotice(STRINGS.errors.hosted.loadMoreChats)
    }
  }, [authFailure])

  const loadProjectChats = useCallback(async (projectId: string, reset = false) => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted) return
    try {
      const before = reset ? null : projectChatCursors.current.get(projectId)
      const page = await catalogPage<Chat>('/api/cloud/chats', { before, projectId, signal })
      if (signal.aborted) return
      setChats((current) => reset ? mergeById(current, page) : appendPage(current, page))
      if (!reset) olderLoaded.current = true
      projectChatCursors.current.set(projectId, page.length === 0 ? null : catalogCursor(page[page.length - 1]))
      setProjectChatMore((current) => ({ ...current, [projectId]: page.length === 50 }))
    } catch (error) {
      if (!authFailure(error)) setCatalogNotice(STRINGS.errors.hosted.loadProjectChats)
    }
  }, [authFailure])

  return {
    projects,
    chats,
    catalogNotice,
    setCatalogNotice,
    reload,
    lifetime,
    staleOlder,
    hasMoreProjects,
    hasMoreChats,
    projectChatMore,
    loadMoreProjects,
    loadMoreChats,
    loadProjectChats,
  }
}
