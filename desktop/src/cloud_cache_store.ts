import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'

import { app } from 'electron'

export type CloudCacheProject = {
  id: string
  title: string
  created_at_ms: number
}

export type CloudCacheChat = CloudCacheProject & {
  project_id: string | null
}

export type CloudCacheSnapshot = {
  version: 1
  cache_id: string
  origin: string
  email: string
  synced_at_ms: number
  projects: CloudCacheProject[]
  chats: CloudCacheChat[]
}

export type CloudCacheStore = {
  writeSnapshot: (
    target: string | null,
    snapshot: CloudCacheSnapshot,
    current: () => boolean,
  ) => Promise<void>
  removeFile: (target: string | null) => void
}

export function scopedCloudCachePath(origin: string, email: string): string {
  const digest = crypto.createHash('sha256').update(`${origin}\n${email}`).digest('hex')
  return path.join(app.getPath('userData'), `cloud-cache-${digest}.json`)
}

function cleanProject(value: unknown): CloudCacheProject | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null
  const entry = value as { id?: unknown; title?: unknown; created_at_ms?: unknown }
  if (typeof entry.id !== 'string' || entry.id === '') return null
  if (typeof entry.title !== 'string') return null
  if (
    typeof entry.created_at_ms !== 'number' ||
    !Number.isSafeInteger(entry.created_at_ms) ||
    entry.created_at_ms < 0
  )
    return null
  return { id: entry.id, title: entry.title, created_at_ms: entry.created_at_ms }
}

function cleanChat(value: unknown): CloudCacheChat | null {
  const project = cleanProject(value)
  if (project === null) return null
  const projectId = (value as { project_id?: unknown }).project_id
  if (projectId !== undefined && projectId !== null && typeof projectId !== 'string') return null
  return { ...project, project_id: typeof projectId === 'string' ? projectId : null }
}

export function cleanCloudCacheList(value: unknown, chat: true): CloudCacheChat[] | null
export function cleanCloudCacheList(value: unknown, chat: false): CloudCacheProject[] | null
export function cleanCloudCacheList(
  value: unknown,
  chat: boolean,
): CloudCacheProject[] | CloudCacheChat[] | null {
  if (!Array.isArray(value) || value.length > 100) return null
  const items: Array<CloudCacheProject | CloudCacheChat> = []
  for (const entry of value) {
    const clean = chat ? cleanChat(entry) : cleanProject(entry)
    if (clean === null) return null
    items.push(clean)
  }
  return items as CloudCacheProject[] | CloudCacheChat[]
}

export function sweepCloudCacheTempFiles(): void {
  const directory = app.getPath('userData')
  void fs.promises
    .readdir(directory)
    .then(async (entries) => {
      for (const entry of entries) {
        if (!entry.startsWith('cloud-cache-') || !entry.endsWith('.tmp')) continue
        await fs.promises.rm(path.join(directory, entry), { force: true }).catch(() => {})
      }
    })
    .catch(() => {})
}

export function createCloudCacheStore(cacheId: string): CloudCacheStore {
  let writes = Promise.resolve()

  const writeSnapshot = (
    target: string | null,
    snapshot: CloudCacheSnapshot,
    current: () => boolean,
  ) => {
    writes = writes
      .catch(() => {})
      .then(async () => {
        if (target === null) return
        const temporary = `${target}.${process.pid}.${cacheId}.tmp`
        try {
          if (!current()) return
          await fs.promises.mkdir(path.dirname(target), { recursive: true })
          if (!current()) return
          await fs.promises.writeFile(temporary, JSON.stringify(snapshot), { mode: 0o600 })
          if (!current()) {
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

  const removeFile = (target: string | null) => {
    if (target === null) return
    writes = writes
      .catch(() => {})
      .then(async () => {
        try {
          const raw = await fs.promises.readFile(target, 'utf8').catch(() => null)
          if (raw !== null) {
            const parsed = JSON.parse(raw) as { cache_id?: unknown } | null
            const parsedCacheId = parsed?.cache_id
            if (typeof parsedCacheId === 'string' && parsedCacheId !== cacheId) return
          }
          await fs.promises.rm(target, { force: true })
        } catch {}
      })
  }

  return { writeSnapshot, removeFile }
}
