import crypto from 'node:crypto'

import type { Session } from 'electron'

import { createCloudCacheClient, parseUrl } from './cloud_cache_protocol'
import type { CloudCacheChat, CloudCacheProject } from './cloud_cache_store'
import {
  cleanCloudCacheList,
  createCloudCacheStore,
  scopedCloudCachePath,
} from './cloud_cache_store'

const ITEM_MUTATION_PATH = /^\/api\/cloud\/(projects|chats)\/[^/]+$/

function isCatalogPage(pathname: string): boolean {
  return pathname === '/api/cloud/projects' || pathname === '/api/cloud/chats'
}

function isCatalogMutation(method: string, pathname: string): boolean {
  if (method === 'POST' && isCatalogPage(pathname)) return true
  return (method === 'PATCH' || method === 'DELETE') && ITEM_MUTATION_PATH.test(pathname)
}

export function createCloudCache(
  remoteSession: Session,
  origin: string,
): { refresh: () => Promise<boolean>; invalidate: () => void } {
  const cacheId = crypto.randomUUID()
  const requestTag = `acpc-desktop-cache-${cacheId}`
  const store = createCloudCacheStore(cacheId)
  const client = createCloudCacheClient(remoteSession, origin, requestTag)
  const requestGenerations = new Map<number, number>()
  let generation = 0,
    signedIn = false,
    syncedOnce = false,
    queued = false,
    retryAttempts = 0
  let identity: string | null = null,
    file: string | null = null
  let running: Promise<boolean> | null = null
  let retryTimer: ReturnType<typeof setTimeout> | null = null

  const adopt = (email: string) => {
    signedIn = true
    identity = email
    file = scopedCloudCachePath(origin, email)
  }
  const invalidate = () => {
    if (retryTimer !== null) clearTimeout(retryTimer)
    retryTimer = null
    retryAttempts = 0
    queued = false
    generation += 1
    signedIn = false
    syncedOnce = false
    const target = file
    identity = null
    file = null
    store.removeFile(target)
  }
  const syncIdentity = async (): Promise<string | null> => {
    const read = await client.readSession()
    if (read.kind === 'unauthorized') invalidate()
    if (read.kind !== 'ok') return null
    if (identity !== null && identity !== read.email) {
      invalidate()
      adopt(read.email)
      queued = true
      return null
    }
    if (identity === null) adopt(read.email)
    return read.email
  }
  const scheduleRetry = (gen: number) => {
    if (gen !== generation || !signedIn || retryTimer !== null || retryAttempts >= 4) return
    const delay = 150 * 2 ** retryAttempts
    retryAttempts += 1
    retryTimer = setTimeout(() => {
      retryTimer = null
      if (gen === generation && signedIn) void refresh()
    }, delay)
  }

  const fetchCatalogLists = async (
    gen: number,
  ): Promise<{ projects: CloudCacheProject[]; chats: CloudCacheChat[] } | null> => {
    try {
      const [projectReply, chatReply] = await Promise.all([
        client.fetchJson('/api/cloud/projects?limit=100'),
        client.fetchJson('/api/cloud/chats?limit=100'),
      ])
      if (gen !== generation) return null
      if (projectReply.status === 401 || chatReply.status === 401) {
        invalidate()
        return null
      }
      if (projectReply.status !== 200 || chatReply.status !== 200) return null
      const projects = cleanCloudCacheList(projectReply.data, false)
      const chats = cleanCloudCacheList(chatReply.data, true)
      if (projects === null || chats === null) return null
      return { projects, chats }
    } catch {
      return null
    }
  }

  const performRefresh = async (gen: number): Promise<boolean> => {
    const before = await syncIdentity()
    if (gen !== generation || before === null) return false
    const catalog = await fetchCatalogLists(gen)
    if (catalog === null) return false
    const after = await syncIdentity()
    if (gen !== generation || after !== before || file === null) return false
    const target = file
    const snapshot = {
      version: 1 as const,
      cache_id: cacheId,
      origin,
      email: before,
      synced_at_ms: Date.now(),
      projects: catalog.projects,
      chats: catalog.chats,
    }
    const current = () => gen === generation && file === target && identity === snapshot.email
    await store.writeSnapshot(target, snapshot, current)
    if (gen !== generation) return false
    syncedOnce = true
    return true
  }

  function refresh(): Promise<boolean> {
    if (!signedIn) return Promise.resolve(false)
    if (running !== null) {
      queued = true
      return running
    }
    const refreshGeneration = generation
    running = Promise.resolve()
      .then(() => performRefresh(refreshGeneration))
      .catch(() => false)
      .then((done) => {
        if (done) {
          if (retryTimer !== null) clearTimeout(retryTimer)
          retryTimer = null
          retryAttempts = 0
        } else scheduleRetry(refreshGeneration)
        return done
      })
      .finally(() => {
        running = null
        if (queued) {
          queued = false
          void refresh()
        }
      })
    return running
  }

  const authenticated = () => {
    signedIn = true
    if (!syncedOnce) void refresh()
  }
  const isOwnRequest = (url: string) => url.includes(`desktop_cache=${requestTag}`)
  const apiPattern = `${origin}/api/*`
  remoteSession.webRequest.onBeforeRequest({ urls: [apiPattern] }, (details, callback) => {
    const own = isOwnRequest(details.url)
    const url = parseUrl(details.url)
    if (!own && details.method === 'POST' && url?.pathname === '/api/auth/otp/verify') invalidate()
    if (!own) requestGenerations.set(details.id, generation)
    if (!own && details.method === 'POST' && url?.pathname === '/api/auth/logout') invalidate()
    callback({})
  })
  const handleCompletedAuth = (method: string, pathname: string): boolean => {
    if (pathname === '/api/auth/otp/verify' && method === 'POST') {
      authenticated()
      return true
    }
    const sessionCheck = pathname === '/api/auth/session' && method === 'GET'
    if (sessionCheck && (generation === 0 || signedIn)) {
      authenticated()
      return true
    }
    return false
  }
  const handleCompletedApi = (method: string, pathname: string): void => {
    if (handleCompletedAuth(method, pathname) || !signedIn) return
    const needsInitialSync = method === 'GET' && !syncedOnce && isCatalogPage(pathname)
    if (needsInitialSync || isCatalogMutation(method, pathname)) void refresh()
  }
  remoteSession.webRequest.onCompleted({ urls: [apiPattern] }, (details) => {
    const requestGeneration = requestGenerations.get(details.id)
    requestGenerations.delete(details.id)
    if (isOwnRequest(details.url) || requestGeneration !== generation) return
    if (details.statusCode === 401) {
      invalidate()
      return
    }
    if (details.statusCode < 200 || details.statusCode >= 300) return
    const url = parseUrl(details.url)
    if (url !== null) handleCompletedApi(details.method, url.pathname)
  })
  remoteSession.webRequest.onErrorOccurred({ urls: [apiPattern] }, (details) => {
    requestGenerations.delete(details.id)
  })
  return { refresh, invalidate }
}
