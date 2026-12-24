const crypto = require('node:crypto')
const fs = require('node:fs')
const path = require('node:path')
const { app } = require('electron')
const { STRINGS } = require('./strings.cjs')

function scopedPath(origin, email) {
  const digest = crypto.createHash('sha256').update(`${origin}\n${email}`).digest('hex')
  return path.join(app.getPath('userData'), `cloud-cache-${digest}.json`)
}

function redirected(response) {
  return response.type === 'opaqueredirect' || (response.status >= 300 && response.status < 400)
}

function cleanProject(value) {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null
  if (typeof value.id !== 'string' || value.id === '') return null
  if (typeof value.title !== 'string') return null
  if (!Number.isSafeInteger(value.created_at_ms) || value.created_at_ms < 0) return null
  return { id: value.id, title: value.title, created_at_ms: value.created_at_ms }
}

function cleanChat(value) {
  const project = cleanProject(value)
  if (project === null) return null
  if (value.project_id !== null && typeof value.project_id !== 'string') return null
  return { ...project, project_id: value.project_id }
}

function cleanList(value, chat) {
  if (!Array.isArray(value) || value.length > 100) return null
  const items = []
  for (const entry of value) {
    const clean = chat ? cleanChat(entry) : cleanProject(entry)
    if (clean === null) return null
    items.push(clean)
  }
  return items
}

function sweepCloudCacheTempFiles() {
  const directory = app.getPath('userData')
  void fs.promises.readdir(directory).then(async (entries) => {
    for (const entry of entries) {
      if (!entry.startsWith('cloud-cache-') || !entry.endsWith('.tmp')) continue
      await fs.promises.rm(path.join(directory, entry), { force: true }).catch(() => {})
    }
  }).catch(() => {})
}

function createCloudCache(remoteSession, origin) {
  const cacheId = crypto.randomUUID()
  const requestTag = `acpc-desktop-cache-${cacheId}`
  let generation = 0
  let signedIn = false
  let syncedOnce = false
  let identity = null
  let file = null
  let running = null
  let queued = false
  let retryTimer = null
  let retryAttempts = 0
  let writes = Promise.resolve()
  const requestGenerations = new Map()

  const tagged = (suffix) => {
    const url = new URL(suffix, origin)
    url.searchParams.set('desktop_cache', requestTag)
    return url.href
  }

  const adopt = (email) => {
    signedIn = true
    identity = email
    file = scopedPath(origin, email)
  }

  const fetchJson = async (suffix) => {
    const response = await remoteSession.fetch(tagged(suffix), {
      cache: 'no-store',
      credentials: 'include',
      redirect: 'manual',
    })
    if (redirected(response)) throw new Error(STRINGS.cloudCache.unexpectedRedirect)
    if (!response.ok) return { status: response.status, data: null }
    return { status: response.status, data: await response.json() }
  }

  const readSession = async () => {
    try {
      const reply = await fetchJson('/api/auth/session')
      if (reply.status === 401) return { kind: 'unauthorized' }
      if (reply.status !== 200 || typeof reply.data !== 'object' || reply.data === null) return { kind: 'error' }
      const email = reply.data.email
      if (typeof email !== 'string' || email === '') return { kind: 'error' }
      return { kind: 'ok', email }
    } catch {
      return { kind: 'error' }
    }
  }

  const writeSnapshot = (snapshot, writeGeneration) => {
    const target = file
    writes = writes
      .catch(() => {})
      .then(async () => {
        if (target === null) return
        const temporary = `${target}.${process.pid}.${cacheId}.tmp`
        try {
          if (writeGeneration !== generation || file !== target || identity !== snapshot.email) return
          await fs.promises.mkdir(path.dirname(target), { recursive: true })
          if (writeGeneration !== generation || file !== target || identity !== snapshot.email) return
          await fs.promises.writeFile(temporary, JSON.stringify(snapshot), { mode: 0o600 })
          if (writeGeneration !== generation || file !== target || identity !== snapshot.email) {
            await fs.promises.rm(temporary, { force: true })
            return
          }
          await fs.promises.rename(temporary, target)
        } catch {
          await fs.promises.rm(temporary, { force: true }).catch(() => {})
        }
      })
    return writes
  }

  const removeFile = (target) => {
    if (target === null) return
    writes = writes
      .catch(() => {})
      .then(async () => {
        try {
          const raw = await fs.promises.readFile(target, 'utf8').catch(() => null)
          if (raw !== null) {
            const parsed = JSON.parse(raw)
            if (typeof parsed?.cache_id === 'string' && parsed.cache_id !== cacheId) return
          }
          await fs.promises.rm(target, { force: true })
        } catch {}
      })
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
    removeFile(target)
  }

  const adoptChangedIdentity = (email) => {
    invalidate()
    adopt(email)
    queued = true
  }

  const scheduleRetry = (refreshGeneration) => {
    if (refreshGeneration !== generation || !signedIn || retryTimer !== null || retryAttempts >= 4) return
    const delay = 150 * (2 ** retryAttempts)
    retryAttempts += 1
    retryTimer = setTimeout(() => {
      retryTimer = null
      if (refreshGeneration !== generation || !signedIn) return
      void refresh()
    }, delay)
  }

  const performRefresh = async (refreshGeneration) => {
    const before = await readSession()
    if (refreshGeneration !== generation) return false
    if (before.kind === 'unauthorized') {
      invalidate()
      return false
    }
    if (before.kind !== 'ok') return false
    if (identity !== null && identity !== before.email) {
      adoptChangedIdentity(before.email)
      return false
    }
    if (identity === null) adopt(before.email)
    if (refreshGeneration !== generation) return false

    let projects
    let chats
    try {
      const [projectReply, chatReply] = await Promise.all([
        fetchJson('/api/cloud/projects?limit=100'),
        fetchJson('/api/cloud/chats?limit=100'),
      ])
      if (refreshGeneration !== generation) return false
      if (projectReply.status === 401 || chatReply.status === 401) {
        invalidate()
        return false
      }
      if (projectReply.status !== 200 || chatReply.status !== 200) return false
      projects = cleanList(projectReply.data, false)
      chats = cleanList(chatReply.data, true)
    } catch {
      return false
    }
    if (projects === null || chats === null) return false

    const after = await readSession()
    if (refreshGeneration !== generation) return false
    if (after.kind === 'unauthorized') {
      invalidate()
      return false
    }
    if (after.kind !== 'ok') return false
    if (identity !== null && identity !== after.email) {
      adoptChangedIdentity(after.email)
      return false
    }
    if (identity !== before.email || file === null) return false

    await writeSnapshot(
      {
        version: 1,
        cache_id: cacheId,
        origin,
        email: before.email,
        synced_at_ms: Date.now(),
        projects,
        chats,
      },
      refreshGeneration,
    )
    if (refreshGeneration !== generation) return false
    syncedOnce = true
    return true
  }

  const refresh = () => {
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
        } else {
          scheduleRetry(refreshGeneration)
        }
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

  const isOwnRequest = (url) => url.includes(`desktop_cache=${requestTag}`)
  const apiPattern = `${origin}/api/*`
  remoteSession.webRequest.onBeforeRequest({ urls: [apiPattern] }, (details, callback) => {
    const own = isOwnRequest(details.url)
    const url = URL.parse(details.url)
    if (!own && details.method === 'POST' && url?.pathname === '/api/auth/otp/verify') invalidate()
    if (!own) requestGenerations.set(details.id, generation)
    if (!own && details.method === 'POST' && url?.pathname === '/api/auth/logout') invalidate()
    callback({})
  })
  remoteSession.webRequest.onCompleted({ urls: [apiPattern] }, (details) => {
    const own = isOwnRequest(details.url)
    const requestGeneration = requestGenerations.get(details.id)
    requestGenerations.delete(details.id)
    if (own || requestGeneration !== generation) return
    if (details.statusCode === 401) {
      invalidate()
      return
    }
    if (details.statusCode < 200 || details.statusCode >= 300) return
    const url = URL.parse(details.url)
    if (url === null) return
    if (url.pathname === '/api/auth/otp/verify' && details.method === 'POST') {
      authenticated()
      return
    }
    if (url.pathname === '/api/auth/session' && details.method === 'GET' && (generation === 0 || signedIn)) {
      authenticated()
      return
    }
    if (details.method === 'GET' && signedIn && !syncedOnce && (url.pathname === '/api/cloud/projects' || url.pathname === '/api/cloud/chats')) {
      void refresh()
    }
    const metadataMutation =
      (details.method === 'POST' && (url.pathname === '/api/cloud/projects' || url.pathname === '/api/cloud/chats')) ||
      ((details.method === 'PATCH' || details.method === 'DELETE') &&
        /^\/api\/cloud\/(projects|chats)\/[^/]+$/.test(url.pathname))
    if (metadataMutation && signedIn) void refresh()
  })
  remoteSession.webRequest.onErrorOccurred({ urls: [apiPattern] }, (details) => {
    requestGenerations.delete(details.id)
  })

  return { refresh, invalidate }
}

module.exports = { createCloudCache, sweepCloudCacheTempFiles }
