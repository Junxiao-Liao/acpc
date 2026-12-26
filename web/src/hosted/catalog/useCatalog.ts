import type { Dispatch, RefObject, SetStateAction } from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import type { Chat, Identity, Project } from '../types'
import { catalogCursor, catalogPage, HostedError, session } from './api'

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
  setFailed: Dispatch<SetStateAction<boolean>>
  setHasMoreChats: Dispatch<SetStateAction<boolean>>
  setHasMoreProjects: Dispatch<SetStateAction<boolean>>
  lifetime: RefObject<AbortController | null>
  trigger: RefObject<(() => Promise<void>) | null>
  projectCursor: RefObject<string | null>
  chatCursor: RefObject<string | null>
  projectMore: RefObject<boolean>
  chatMore: RefObject<boolean>
}

function lastCursor<T extends Parameters<typeof catalogCursor>[0]>(
  items: readonly T[],
): string | null {
  return items.length === 0 ? null : catalogCursor(items[items.length - 1])
}

async function fetchCatalogSnapshot(
  options: CatalogSyncOptions,
  signal: AbortSignal,
): Promise<boolean> {
  try {
    const [newProjects, newChats] = await Promise.all([
      catalogPage<Project>('/api/cloud/projects', { signal }),
      catalogPage<Chat>('/api/cloud/chats', { signal }),
    ])
    if (signal.aborted) return false
    options.setProjects((current) => mergeById(current, newProjects))
    options.setChats((current) => mergeById(current, newChats))
    options.projectCursor.current = lastCursor(newProjects)
    options.chatCursor.current = lastCursor(newChats)
    options.projectMore.current = newProjects.length === 50
    options.chatMore.current = newChats.length === 50
    options.setHasMoreProjects(options.projectMore.current)
    options.setHasMoreChats(options.chatMore.current)
    options.setFailed(false)
    return true
  } catch (error) {
    if (signal.aborted) return false
    if (error instanceof HostedError && error.status === 401) {
      options.setIdentity(null)
      return false
    }
    options.setFailed(true)
    return true
  }
}

function useCatalogSync(options: CatalogSyncOptions) {
  const { setIdentity, lifetime, trigger } = options
  const optionsRef = useRef(options)
  optionsRef.current = options
  useEffect(() => {
    const controller = new AbortController()
    lifetime.current = controller
    const { signal } = controller
    let dirty = false
    let inFlight: Promise<void> | null = null
    let probing = false
    let lastProbe = 0

    const load = async () => {
      while (dirty && !signal.aborted) {
        dirty = false
        const keepRunning = await fetchCatalogSnapshot(optionsRef.current, signal)
        if (!keepRunning) return
      }
    }

    const invalidate = (): Promise<void> => {
      if (signal.aborted) return Promise.resolve()
      dirty = true
      useHosted.getState().catalogChanged()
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
          if (!signal.aborted && error instanceof HostedError && error.status === 401)
            setIdentity(null)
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
  }, [setIdentity, lifetime, trigger])
}

export function useCatalog(setIdentity: (identity: Identity | null) => void) {
  const [projects, setProjects] = useState<Project[] | null>(null)
  const [chats, setChats] = useState<Chat[] | null>(null)
  const [hiddenChats, setHiddenChats] = useState<ReadonlySet<string>>(new Set())
  const [catalogNotice, setCatalogNotice] = useState<string | null>(null)
  const [failed, setFailed] = useState(false)
  const [hasMoreChats, setHasMoreChats] = useState(false)
  const [loadingChats, setLoadingChats] = useState(false)
  const [hasMoreProjects, setHasMoreProjects] = useState(false)
  const [projectChatMore, setProjectChatMore] = useState<Record<string, boolean>>({})
  const lifetime = useRef<AbortController | null>(null)
  const trigger = useRef<(() => Promise<void>) | null>(null)
  const projectCursor = useRef<string | null>(null)
  const chatCursor = useRef<string | null>(null)
  const projectMore = useRef(true)
  const chatMore = useRef(true)
  const projectChatCursors = useRef(new Map<string, string | null>())

  const authFailure = useCallback(
    (error: unknown): boolean => {
      if (error instanceof HostedError && error.status === 401) {
        setIdentity(null)
        return true
      }
      return false
    },
    [setIdentity],
  )

  const shownChats = useMemo(
    () => chats?.filter(({ id }) => !hiddenChats.has(id)) ?? null,
    [chats, hiddenChats],
  )

  const reload = useCallback(() => trigger.current?.() ?? Promise.resolve(), [])

  useCatalogSync({
    setIdentity,
    setProjects,
    setChats,
    setFailed,
    setHasMoreChats,
    setHasMoreProjects,
    lifetime,
    trigger,
    projectCursor,
    chatCursor,
    projectMore,
    chatMore,
  })

  const loadMoreProjects = useCallback(async () => {
    const signal = lifetime.current?.signal
    if (!projectMore.current || signal === undefined || signal.aborted) return
    try {
      const page = await catalogPage<Project>('/api/cloud/projects', {
        before: projectCursor.current,
        signal,
      })
      if (signal.aborted) return
      setProjects((current) => appendPage(current, page))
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
    setLoadingChats(true)
    try {
      const page = await catalogPage<Chat>('/api/cloud/chats', {
        before: chatCursor.current,
        signal,
      })
      if (signal.aborted) return
      setChats((current) => appendPage(current, page))
      chatMore.current = page.length === 50
      setHasMoreChats(chatMore.current)
      if (page.length > 0) chatCursor.current = catalogCursor(page[page.length - 1])
    } catch (error) {
      if (!authFailure(error)) setCatalogNotice(STRINGS.errors.hosted.loadMoreChats)
    } finally {
      if (!signal.aborted) setLoadingChats(false)
    }
  }, [authFailure])

  const loadProjectChats = useCallback(
    async (projectId: string, reset = false) => {
      const signal = lifetime.current?.signal
      if (signal === undefined || signal.aborted) return
      try {
        const before = reset ? null : projectChatCursors.current.get(projectId)
        const page = await catalogPage<Chat>('/api/cloud/chats', { before, projectId, signal })
        if (signal.aborted) return
        setChats((current) => (reset ? mergeById(current, page) : appendPage(current, page)))
        projectChatCursors.current.set(projectId, lastCursor(page))
        setProjectChatMore((current) => ({ ...current, [projectId]: page.length === 50 }))
      } catch (error) {
        if (!authFailure(error)) setCatalogNotice(STRINGS.errors.hosted.loadProjectChats)
      }
    },
    [authFailure],
  )

  const hideChat = useCallback((id: string) => {
    setHiddenChats((current) => new Set([...current, id]))
  }, [])

  const showChatAgain = useCallback((id: string) => {
    setHiddenChats((current) => new Set([...current].filter((hidden) => hidden !== id)))
  }, [])

  const forgetProject = useCallback((id: string) => {
    setProjects((current) => current?.filter((project) => project.id !== id) ?? null)
    setChats((current) => current?.filter((chat) => chat.project_id !== id) ?? null)
  }, [])

  return {
    projects,
    chats: shownChats,
    failed,
    hideChat,
    showChatAgain,
    forgetProject,
    catalogNotice,
    setCatalogNotice,
    reload,
    lifetime,
    hasMoreProjects,
    hasMoreChats,
    loadingChats,
    projectChatMore,
    loadMoreProjects,
    loadMoreChats,
    loadProjectChats,
  }
}
