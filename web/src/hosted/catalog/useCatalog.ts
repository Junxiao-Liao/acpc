import type { Dispatch, RefObject, SetStateAction } from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useToast } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import { openReopenedStream } from '../reopenedStream'
import type { Chat, Identity, ListItem, Project } from '../types'
import { catalogCursor, catalogPage, HostedError, session } from './api'
import {
  afterNewestPage,
  afterOlderPage,
  type LoadedPart,
  NOTHING_LOADED,
  PAGE_LENGTH,
  withPage,
} from './listPages'

type Loaded = { projects: LoadedPart; chats: LoadedPart }

const NOTHING: Loaded = { projects: NOTHING_LOADED, chats: NOTHING_LOADED }

type CatalogSyncOptions = {
  setIdentity: (identity: Identity | null) => void
  setProjects: Dispatch<SetStateAction<Project[] | null>>
  setChats: Dispatch<SetStateAction<Chat[] | null>>
  setFailed: Dispatch<SetStateAction<boolean>>
  setLoaded: Dispatch<SetStateAction<Loaded>>
  lifetime: RefObject<AbortController | null>
  trigger: RefObject<(() => Promise<void>) | null>
}

const cursorOf = (item: ListItem | null) => (item === null ? null : catalogCursor(item))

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
    options.setProjects((current) => withPage(current, newProjects))
    options.setChats((current) => withPage(current, newChats))
    options.setLoaded(({ projects, chats }) => ({
      projects: afterNewestPage(projects, newProjects),
      chats: afterNewestPage(chats, newChats),
    }))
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
    const checkSignIn = () => {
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
    const closeStream = openReopenedStream('/api/cloud/catalog/changes', {
      event: 'catalog_changed',
      onEvent: () => void invalidate(),
      onOpen: (again) => {
        if (again) void invalidate()
      },
      onError: checkSignIn,
    })

    return () => {
      closeStream()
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
  const setCatalogNotice = useProblem(useToast())
  const [failed, setFailed] = useState(false)
  const [loadingChats, setLoadingChats] = useState(false)
  const [listedChats, setListedChats] = useState(PAGE_LENGTH)
  const [loaded, setLoaded] = useState(NOTHING)
  const [projectChats, setProjectChats] = useState<Record<string, LoadedPart>>({})
  const lifetime = useRef<AbortController | null>(null)
  const trigger = useRef<(() => Promise<void>) | null>(null)
  const loadedRef = useRef(loaded)
  loadedRef.current = loaded
  const projectChatsRef = useRef(projectChats)
  projectChatsRef.current = projectChats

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
    setLoaded,
    lifetime,
    trigger,
  })

  const loadOlder = useCallback(
    async <T extends ListItem>(
      kind: keyof Loaded,
      add: (page: readonly T[]) => void,
    ): Promise<boolean> => {
      const signal = lifetime.current?.signal
      const { more, oldest } = loadedRef.current[kind]
      if (signal === undefined || signal.aborted) return false
      if (!more) return true
      try {
        const page = await catalogPage<T>(`/api/cloud/${kind}`, {
          before: cursorOf(oldest),
          signal,
        })
        if (signal.aborted) return false
        add(page)
        setLoaded((now) => ({ ...now, [kind]: afterOlderPage(now[kind], oldest, page) }))
        return true
      } catch (error) {
        return authFailure(error)
      }
    },
    [authFailure],
  )

  const loadOlderProjects = useCallback(
    () =>
      loadOlder<Project>('projects', (page) => setProjects((current) => withPage(current, page))),
    [loadOlder],
  )

  const loadOlderChats = useCallback(
    () => loadOlder<Chat>('chats', (page) => setChats((current) => withPage(current, page))),
    [loadOlder],
  )

  const loadMoreProjects = useCallback(async () => {
    setCatalogNotice(null)
    if (!(await loadOlderProjects())) setCatalogNotice(STRINGS.errors.hosted.loadMoreProjects)
  }, [loadOlderProjects, setCatalogNotice])

  const loadedChats = shownChats?.length ?? 0

  const listMoreChats = useCallback(async () => {
    const wanted = listedChats + PAGE_LENGTH
    setCatalogNotice(null)
    if (loadedChats < wanted) {
      setLoadingChats(true)
      const isLoaded = await loadOlderChats()
      setLoadingChats(false)
      if (!isLoaded) return setCatalogNotice(STRINGS.errors.hosted.loadMoreChats)
    }
    setListedChats(wanted)
  }, [listedChats, loadedChats, loadOlderChats, setCatalogNotice])

  const loadOlderItems = useCallback(async (): Promise<boolean> => {
    const answers = await Promise.all([loadOlderChats(), loadOlderProjects()])
    return answers.every(Boolean)
  }, [loadOlderChats, loadOlderProjects])

  const loadProjectChats = useCallback(
    async (projectId: string, newest = false) => {
      const signal = lifetime.current?.signal
      if (signal === undefined || signal.aborted) return
      setCatalogNotice(null)
      const { oldest } = projectChatsRef.current[projectId] ?? NOTHING_LOADED
      try {
        const before = newest ? null : cursorOf(oldest)
        const page = await catalogPage<Chat>('/api/cloud/chats', { before, projectId, signal })
        if (signal.aborted) return
        setChats((current) => withPage(current, page))
        setProjectChats((current) => {
          const part = current[projectId] ?? NOTHING_LOADED
          const now = newest ? afterNewestPage(part, page) : afterOlderPage(part, oldest, page)
          return { ...current, [projectId]: now }
        })
      } catch (error) {
        if (!authFailure(error)) setCatalogNotice(STRINGS.errors.hosted.loadProjectChats)
      }
    },
    [authFailure, setCatalogNotice],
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
    setCatalogNotice,
    reload,
    lifetime,
    hasMoreProjects: loaded.projects.oldest !== null && loaded.projects.more,
    listedChats,
    hasMoreChats: loaded.chats.oldest !== null && (loaded.chats.more || loadedChats > listedChats),
    loadingChats,
    hasMoreProjectChats: (projectId: string) => projectChats[projectId]?.more === true,
    loadMoreProjects,
    listMoreChats,
    hasOlderItems: loaded.projects.more || loaded.chats.more,
    loadOlderItems,
    loadProjectChats,
  }
}
